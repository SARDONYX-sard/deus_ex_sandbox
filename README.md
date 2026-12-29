# deus_ex_sandbox

日本語化済みの Steam 版 Deus Ex を Windows で動かす実験用ランチャーです。ゲーム本体・日本語パッチ・翻訳本文は同梱しません。シングルプレイ専用です。

## 起動

1. 書き込み可能な場所で `deus_ex_sandbox.exe` を起動します。ソースからは Git Bash で `rtk cargo run --locked` を実行します。
2. ゲームフォルダーには `System` がある親フォルダーを指定します。対応するファイルのハッシュは [互換性情報](docs/compatibility/manifest_deus_ex_steam_ja.json) にあります。
3. 画面サイズを選び、プレイを押します。初回に約 730 MB をコピーします。元のセーブは自動移行しません。
4. 操作できる状態で **J** を押すと肩越し視点、**H** で一人称に戻ります。会話やロード後に視点が戻ったら J を押してください。

eframe の設定画面から別プロセスでオリジナルのゲームを起動します。OpenGL の解像度と視野角を設定し、歩行時の揺れを抑えます。日本語の小さい文字はビットマップの中間色を明るくします。書体と文字サイズは元のままです。肩越しの照準は近距離でずれることがあります。精密な射撃には H を使ってください。

## 保存と翻訳

配布版では実行ファイルの隣、開発時はリポジトリ直下に `dx_data` を作ります。セーブは `Save`、設定は `settings.json` です。派生ファイルは同じインストールを前提に再利用します。ゲームの版を変える場合は別の配布フォルダーを使用してください。

- ランチャーは英語と日本語に対応します。右上の言語選択で `system` は Windows に従います。実行ファイルの隣の `locales/ja.json` が内蔵版に優先します。独自言語は「custom.json を作成」で出力し、値だけを翻訳してから選択します。
- 「ゲーム本文を書き出す」で `dx_data/translation.json` を作成します。既存ファイルは上書きしません。UTF-8 の JSON で値だけを編集し、次回のプレイ時に適用します。キーを削除すれば該当項目が原文に戻ります。
- CP932 に収まる文字を使い、書籍のタグ、改行、メニューの書式指定子を維持してください。すべての文字がゲームのフォントに含まれるとは限りません。
- 変更した JSON やゲームファイルを含む `dx_data` は配布物に含めないでください。

## 開発

Git Bash でリポジトリ直下から実行します。

```bash
rtk cargo fmt --all --check
rtk cargo clippy --workspace --all-targets --locked -- -D warnings
rtk cargo test --workspace --locked
rtk cargo xtask export-text
rtk cargo xtask prepare
rtk cargo install-bin stage/deus_ex_sandbox --release --locked
```

`test_games.example.json` を `test_games.json` にコピーすると xtask 用のゲームパスを変更できます。実機用の翻訳テストは既定のインストール先で `rtk cargo test -p dx_translation -- --include-ignored` を使います。[設計](docs/ja/DESIGN.md)も参照してください。

