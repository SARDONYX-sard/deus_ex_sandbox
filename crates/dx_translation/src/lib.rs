//! Game text is always rebuilt from the user's original CP932 files.
use dx_unreal::{checked, compact, read_index as idx};
use encoding_rs::SHIFT_JIS;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

pub type Table = BTreeMap<String, String>;
const PACKAGES: [(&str, &str); 2] = [
    (
        "DeusExText.u",
        "cbaed2ea3d509e770b338edbf9d86b9be65b6fb0efea76b7c04fe706883c7c79",
    ),
    (
        "DeusExConText.u",
        "f8ea860787477dbd4e2623075ed07de2ce58478e65e9bd28d92c6fb5fb1727e8",
    ),
];

fn text(data: &[u8]) -> String {
    SHIFT_JIS.decode(data).0.into_owned()
}

fn replace(
    id: String,
    bytes: &[u8],
    edits: &Table,
    original: &mut Table,
) -> io::Result<Option<Vec<u8>>> {
    let source = text(bytes);
    let value = edits.get(&id);
    let changed = value.is_some_and(|s| s != &source);
    original.insert(id.clone(), source);
    if !changed {
        return Ok(None);
    }
    let value = value.unwrap();
    let (out, _, bad) = SHIFT_JIS.encode(value);
    if bad || value.contains('\0') || out.len() > 65530 {
        return Err(io::Error::other(format!("Invalid CP932 text: {id}")));
    }
    Ok(Some(out.into_owned()))
}

fn menu(data: &[u8], edits: &Table, original: &mut Table) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    let mut section = String::new();
    for line in data.split_inclusive(|b| *b == 10) {
        let end = line
            .iter()
            .position(|b| matches!(b, 10 | 13))
            .unwrap_or(line.len());
        if line.starts_with(b"[") {
            section = text(&line[..end]);
        }
        if let Some(eq) = line.iter().position(|b| *b == b'=')
            && end >= eq.saturating_add(3)
            && line[eq.saturating_add(1)] == 34
            && line[end.saturating_sub(1)] == 34
        {
            let id = format!("DeusEx.int/{section}/{}", text(&line[..eq]));
            let old = &line[eq.saturating_add(2)..end.saturating_sub(1)];
            if let Some(new) = replace(id.clone(), old, edits, original)? {
                let formats = |s: &[u8]| {
                    s.windows(2)
                        .filter(|w| w[0] == 37)
                        .map(|w| w[1])
                        .collect::<Vec<_>>()
                };
                if new.iter().any(|b| matches!(*b, 10 | 13 | 34)) || formats(&new) != formats(old) {
                    return Err(io::Error::other(format!(
                        "Invalid line or format parameters: {id}"
                    )));
                }
                result.extend(&line[..eq.saturating_add(2)]);
                result.extend(new);
                result.extend(&line[end.saturating_sub(1)..]);
                continue;
            }
        }
        result.extend(line);
    }
    Ok(result)
}

fn field_size(info: u8, data: &[u8]) -> (usize, usize) {
    match (info >> 4) & 7 {
        0 => (1, 0),
        1 => (2, 0),
        2 => (4, 0),
        3 => (12, 0),
        4 => (16, 0),
        5 => (data[0] as usize, 1),
        6 => (
            u16::from_le_bytes(data[..2].try_into().unwrap()) as usize,
            2,
        ),
        _ => (
            u32::from_le_bytes(data[..4].try_into().unwrap()) as usize,
            4,
        ),
    }
}

fn string_property(bytes: &[u8], book: bool) -> io::Result<(usize, usize)> {
    let start = if book {
        1
    } else {
        2usize.saturating_add(field_size(bytes[1], &bytes[2..]).1)
    };
    let mut p = start;
    let len = idx(bytes, &mut p);
    if len <= 0
        || p.saturating_add(len as usize) > bytes.len()
        || bytes[p.saturating_add(len as usize).saturating_sub(1)] != 0
        || (!book
            && p.saturating_add(len as usize).saturating_sub(start)
                != field_size(bytes[1], &bytes[2..]).0)
    {
        return Err(io::Error::other("Unexpected localized string layout"));
    }
    Ok((p, p.saturating_add(len as usize)))
}

fn rewrite(bytes: &[u8], book: bool, end: usize, new: &[u8]) -> Vec<u8> {
    let len = compact(new.len().saturating_add(1));
    let size = len.len().saturating_add(new.len()).saturating_add(1);
    let mut out = vec![bytes[0]];
    if !book {
        if size < 256 {
            out.extend([0x5d, u8::try_from(size).unwrap()]);
        } else {
            out.push(0x6d);
            out.extend((u16::try_from(size).unwrap()).to_le_bytes());
        }
    }
    out.extend(len);
    out.extend(new);
    out.push(0);
    out.extend(&bytes[end..]);
    out
}

// The two SHA-256-verified packages have a final export table. Append edited
// objects before it, preserving offsets into every unmodified native object.
fn package(file: &str, b: &[u8], edits: &Table, original: &mut Table) -> io::Result<Vec<u8>> {
    let u = |i: usize| u32::from_le_bytes(b[i..][..4].try_into().unwrap()) as usize;
    let mut p = u(16);
    let mut names = Vec::new();
    for _ in 0..u(12) {
        let n = idx(b, &mut p) as usize;
        names.push(text(&b[p..p.saturating_add(n).saturating_sub(1)]));
        p = p.saturating_add(n).saturating_add(4);
    }
    let book = file == PACKAGES[0].0;
    let mut out = b[..u(24)].to_vec();
    let mut table = Vec::new();
    p = u(24);
    for _ in 0..u(20) {
        let entry = p;
        let class = idx(b, &mut p);
        idx(b, &mut p);
        p = p.saturating_add(4);
        let name = &names[idx(b, &mut p) as usize];
        p = p.saturating_add(4);
        let meta = p;
        let size = idx(b, &mut p) as usize;
        let off = if size > 0 { idx(b, &mut p) as usize } else { 0 };
        if size > 0 && (class == -2 || (!book && matches!(class, -14 | -21))) {
            let obj = &b[off..off.saturating_add(size)];
            let (start, end) =
                string_property(obj, book).map_err(|e| io::Error::other(format!("{name}: {e}")))?;
            let key = format!("{file}/{name}");
            if let Some(new) = replace(key, &obj[start..end.saturating_sub(1)], edits, original)? {
                let changed = rewrite(obj, book, end, &new);
                table.extend(&b[entry..meta]);
                table.extend(compact(changed.len()));
                table.extend(compact(out.len()));
                out.extend(changed);
                continue;
            }
        }
        table.extend(&b[entry..p]);
    }
    let offset = u32::try_from(out.len()).map_err(io::Error::other)?;
    out[24..28].copy_from_slice(&offset.to_le_bytes());
    out.extend(table);
    Ok(out)
}

fn process(src: &Path, edits: &Table, dest: Option<&Path>) -> io::Result<Table> {
    let mut original = Table::new();
    let mut files = vec![(
        "DeusEx.int",
        menu(&fs::read(src.join("DeusEx.int"))?, edits, &mut original)?,
    )];
    for (file, hash) in PACKAGES {
        let data = checked(src, file, hash)?;
        files.push((file, package(file, &data, edits, &mut original)?));
    }
    if let Some(id) = edits.keys().find(|k| !original.contains_key(*k)) {
        return Err(io::Error::other(format!("Unknown translation ID: {id}")));
    }
    if let Some(dir) = dest {
        for (file, data) in files {
            fs::write(dir.join(file), data)?;
        }
    }
    Ok(original)
}

pub fn export(src: &Path, json: &Path) -> io::Result<usize> {
    let table = process(src, &Table::new(), None)?;
    let data = serde_json::to_vec_pretty(&table)?;
    fs::File::create_new(json)?.write_all(&data)?;
    Ok(table.len())
}
pub fn apply(src: &Path, dest: &Path, json: &Path) -> io::Result<()> {
    let edits = match fs::read(json) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Table::new(),
        Err(e) => return Err(e),
    };
    process(src, &edits, Some(dest))?;
    Ok(())
}

#[test]
fn length_changes() {
    for n in [1, 62, 63, 252, 255, 256, 8000] {
        let source = [6, 0x5d, 3, 2, 65, 0, 99];
        let new = rewrite(&source, false, 6, &vec![65; n]);
        let (a, b) = string_property(&new, false).unwrap();
        assert_eq!(b.checked_sub(a), n.checked_add(1));
        assert_eq!(new[b], 99);
    }
}
#[test]
fn menu_safety() {
    let input = b"[Menu]\r\nName=\"%s\"\r\n";
    for bad in ["%d", "%s\nBad", "%s🎮"] {
        let edits = Table::from([("DeusEx.int/[Menu]/Name".into(), bad.into())]);
        assert!(menu(input, &edits, &mut Table::new()).is_err());
    }
}

#[test]
#[ignore = "requires installed game"]
fn local_round_trip() {
    let src = Path::new(r"E:\STEAM\steamapps\common\Deus Ex\System");
    let table = process(src, &Table::new(), None).unwrap();
    println!("{} records", table.len());
    for (file, hash) in PACKAGES {
        let b = checked(src, file, hash).unwrap();
        assert_eq!(package(file, &b, &table, &mut Table::new()).unwrap(), b);
        let key = table.keys().find(|s| s.starts_with(file)).unwrap();
        let edits = Table::from([(key.clone(), "テスト".repeat(100))]);
        let rebuilt = package(file, &b, &edits, &mut Table::new()).unwrap();
        let mut parsed = Table::new();
        package(file, &rebuilt, &Table::new(), &mut parsed).unwrap();
        assert_eq!(parsed[key], edits[key]);
    }
}
