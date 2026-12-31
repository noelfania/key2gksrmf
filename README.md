
<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/noelfania/key2gksrmf/main/doc/images/app-icon-dark.png" />
    <img width="50" src="https://raw.githubusercontent.com/noelfania/key2gksrmf/main/doc/images/app-icon.png" alt="key2gksrmf" />
  </picture>
  <b>key2gksrmf</b>
</p>

<p >
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-blue" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/rust-edition%202021-orange" alt="Rust 2021" />
</p>



## プレビュー

<p>
  <img src="./doc/images/capture-app-mainWindow.gif" alt="物理キーを打つとハングルが入力される様子" width="504" />
</p>

QWERTY キーをそのまま打つだけでハングルになります。下の `Keys` は実際に押したキーです。

| 押したキー | 入力される文字 |
|---|---|
| `tkfkddms anjek anjek` | 사랑은 뭐다 뭐다 |
| `dlal tntlrdj` `F1` `red ocean!` | 이미 수식어 red ocean! |
| `F1` `sks` `F1` `breakin' my rules again` | 난 breakin' my rules again |
| `F1` `dkfwksgdk wlfngks rjf~` | 알잖아 지루한 걸~ |

`F1` でハングルと英字を切り替えます。最後にトレーメニューの `Theme` でダークに切り替えています。

<p>
  <img src="./doc/images/layout.png" alt="ライトテーマとダークテーマ" width="700" />
</p>




## 概要

| 項目 | 内容 |
|---|---|
| プロジェクト名 | key2gksrmf |
| サービス名 | 物理キーをハングルに変換 |
| 対象ユーザー | 韓国語キーボードレイアウトがない Windows ユーザー |
| プラットフォーム | Windows 10/11 (Win32 ネイティブ) |

QWERTY 物理キーを二式（두벌식）ハングルにリアルタイム変換するトレー常駐アプリです。インストール不要の単一 exe で動作します。

## 主な機能

- 物理キー基準の二式ハングル入力（例: `gksrmf` → `한글`）
- `F1` または上部バーの `한` / `A` で韓/英モード切り替え
- `Ctrl+Z` で何段階でも元に戻す、`Ctrl+Y` / `Ctrl+Shift+Z` でやり直し
- エクスプローラーでコピーしたファイルを貼り付けると、フルパスを `"` で囲んで 1 行ずつ入力
- 単語折り返し（`Alt+Z`）、タブ・改行記号の表示、行番号、常に手前に表示
- タイトルバーのない 1 行だけのコンパクトな上部バー（ボタンのない所をドラッグしてウィンドウを移動）
- ウィンドウ透明度 0〜80%
- お絵描きモード（筆ボタン）: 透明にすると紙だけが透け、背後の絵をなぞって描ける。画像のコピーと PNG 保存に対応
- テーマ選択（トレーメニュー `Theme`）: Windows の設定に追従（既定）/ ライト / ダーク。高 DPI 対応
- 音量キー（トレーメニュー `Volume Keys`、既定はオフ）: どのアプリを使っていても `Scroll Lock` で Windows の音量を下げ、`Pause` で上げる
- 翻訳レンズ（翻訳ボタン / `F2`）: 透明にしたウィンドウを日本語や英語の上に重ね、行にマウスを止めると、助詞を除いた名詞・動詞・形容詞を基本形と韓国語の意味で一覧表示。漢字を含む語には読みも付く（内蔵辞書・オフライン。Windows の日本語または英語の OCR が必要）
- トレー常駐（閉じても終了せず非表示）、二重起動防止
- 設定は exe と同じフォルダの `config.json` に保存

## Web デモ

**[GitHub Pages](https://noelfania.github.io/key2gksrmf/)** でブラウザ版エディタを試せます。

Type Hangul with physical QWERTY keys — no Korean IME required.  
한글 자판·IME 없이 영문 키보드로 두벌식 한글 입력（예: `gksrmf` → `한글`）.

- `F1` または `ㅎ / A` で韓/英モード切り替え
- Windows ネイティブ版のダウンロードは下記 Releases を利用

## ダウンロード

**[GitHub Releases](https://github.com/noelfania/key2gksrmf/releases)** から `key2gksrmf-v*-win64.zip` をダウンロードし、解凍して `key2gksrmf.exe` を実行してください。

> **Edge でのダウンロードについて**  
> `.exe` 単体は SmartScreen によりダウンロード自体がブロックされることがあります。  
> そのため Releases では zip のみ配布しています。zip は通常ダウンロードできます。  
> 初回実行時は「詳細情報」→「実行」で起動してください（未署名 exe のため）。

初回実行時、exe と同じフォルダに `config.json` が作成されます。

開発者向け（ビルド・リリース・Pages）: [doc/dev-guide.md](doc/dev-guide.md)  
詳細設計・サービス仕様: [doc/app-detailed-design.md](doc/app-detailed-design.md)  
内蔵辞書の出典とライセンス（韓国語版ウィクショナリー CC BY-SA 4.0、Unicode Unihan）: [assets/dict/LICENSE.md](assets/dict/LICENSE.md)


