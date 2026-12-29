use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::PathBuf,
};
type Table = BTreeMap<String, String>;
const JA: &str = include_str!("../dist/locales/ja.json");
fn directory() -> PathBuf {
    std::env::current_exe().unwrap().with_file_name("locales")
}
pub fn available() -> Vec<String> {
    let mut names = vec!["en".to_owned(), "ja".to_owned()];
    if let Ok(dir) = fs::read_dir(directory()) {
        for e in dir.flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "json")
                && let Some(name) = path.file_stem().and_then(|x| x.to_str())
                && name != "system"
            {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    names.dedup();
    names.insert(0, "system".into());
    names
}
pub fn load(lang: &str) -> io::Result<Table> {
    let system = sys_locale::get_locale().unwrap_or_default();
    let lang = if lang == "system" {
        system.split(['-', '_']).next().unwrap_or("en")
    } else {
        lang
    };
    if lang == "en" || !available().iter().any(|s| s == lang) {
        return Ok(Table::new());
    }
    let path = directory().join(format!("{lang}.json"));
    let data = if lang == "ja" && !path.exists() {
        JA.to_string()
    } else {
        fs::read_to_string(path)?
    };
    Ok(serde_json::from_str(&data)?)
}
pub fn custom() -> io::Result<PathBuf> {
    fs::create_dir_all(directory())?;
    let path = directory().join("custom.json");
    let mut table: Table = serde_json::from_str(JA)?;
    for (key, value) in &mut table {
        value.clone_from(key)
    }
    let mut file = fs::File::create_new(&path)?;
    file.write_all(&serde_json::to_vec_pretty(&table)?)?;
    Ok(path)
}
#[test]
fn japanese_labels() {
    let table: Table = serde_json::from_str(JA).unwrap();
    for s in include_str!("main.rs").split("tr(\"").skip(1) {
        let key = s.split('"').next().unwrap().replace("\\\\", "\\");
        assert!(table.contains_key(&key), "{key}");
    }
}

pub fn translated(labels: &Table, key: &str) -> String {
    labels
        .get(key)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}
