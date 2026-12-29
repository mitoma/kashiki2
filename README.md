<p align="center">
<img src="doc/assets/kashikishi-icon.png" alt="炊紙のアイコン" style="width: 15em;"><br/>
炊紙 kashikishi
</p>

----

# 炊紙 kashikishi

炊紙は三次元空間上でテキストを編集できるテキストエディタです。「かしきし」と発音します。

Rust & WebGPU(wgpu) で開発されてます。

> [!NOTE]
> この README 文書のオリジナルは GitHub 上で管理されています。
> https://github.com/mitoma/kashiki2

> [!WARNING]
> このソフトウェアは現在開発中のため破壊的な仕様変更が随時入ります。

## モチベーション

世のテキスト編集は未だに貧相なユーザーインタフェイスを引きずったままです。  
例えば "A" というキーを押せば何のインタラクションもなく "A" という文字が突如画面に登場し、"Delete" を押せば瞬く間に消え去ってしまいます。  
カーソルは画面の右端に消えたかと思えばいきなり左端に登場します。

このAR/VR時代、文字列という一次元のバイト列がいつまでも紙の時代を踏襲して二次元空間にレイアウトされ、貧しいインタラクションで表現される前提ではいけません。  
文章は三次元空間上に自由に、滑らかにレイアウトされるべきでしょう。(確たる根拠なし)

炊紙ではこのような考え方に基づき、三次元空間上でテキストを編集するユーザーインタフェイスの価値検証を目的に開発されています。

## 特徴

炊紙は内部的に三次元空間上にテキストを配置しているため以下のような特徴を備えています。

### 文書編集の各種操作が滑らか

フォントの描画を GPU 側で行い、イージング関数に基づいたアニメーションを行い既存のテキストエディタにはない滑らかな編集体験を実現しています。

2024年時点の PC であれば多くの環境で 60fps で動作する見込みです。

<img src="doc/assets/input-text.gif" alt="文字入力" style="width: 30em;">

### 拡大縮小、文字・行間の調整がシームレス

フォントをベクタグラフィックとして扱っているため、拡大縮小が滑らかです。  
また、文字間・行間の変更をテキスト編集にとって第一級の操作と考えているため、編集中にシームレスに調整できます。 

<img src="doc/assets/vector-smooth.gif" alt="ベクターグラフィックでスムース" style="width: 30em;">

### 縦書きができる

日本語は縦書きが基本ですが、十分に縦書きに対応したテキストエディタは多くはありません。  
しかし、文章は縦に見たり横に見たり、レイアウトを柔軟に変えて読み直すことで深い洞察を得ることができます。  
炊紙では文書編集中に縦書き、横書きを即座に切り替えられます。

<img src="doc/assets/tate-yoko.gif" alt="縦書き" style="width: 30em;">

### 箇条書き

箇条書きを入力すると自動的にインデントが付きます。  
これは単に私の文章編集上の好みに過ぎません。

<img src="doc/assets/kajo-gaki.gif" alt="箇条書き" style="width: 30em;">

### (実験的)サイケデリックモード

投げやりな気分の時にはサイケデリックモードを有効にしてみてください。

<img src="doc/assets/psychedelic-mode.gif" alt="サイケデリックモード" style="width: 30em;">

### (実験的)ARモード

[Rokid Max](https://jp.rokid.com/products/rokid-max) という AR デバイスを所有していて Windows を利用している場合に限り、AR モードを有効にできます。  
ヘッドトラッキングにより、より三次元空間を活かしたテキスト編集体験ができます。

<img src="doc/assets/ar-mode.gif" alt="ARモード" style="width: 30em;">

### Emacs like なキーバインド

炊紙は Emacs のキーバインドをベースにしています。  
これは非常に深い思索・検討の末に至った合理的理由がありますがドキュメント上は単に私の好みとしておきます。

メモモードに応じて同じキーの操作が切り替わります。`Ctrl + Z` `C` は現在のメモ帳への追加、`Ctrl + Z` `K` はカテゴリーメモ帳では削除、タグメモ帳では削除確認を開きます。`Ctrl + X` `Ctrl + S` の保存や、通常の編集・画面操作は共通です。タグメモ帳では `Ctrl + X` `Ctrl + F` で、表示していないメモも含めて開くメモを選択できます。

カテゴリーメモ帳・タグメモ帳では、`F9` またはコマンドパレットの「編集コントロールパネルの表示を切り替え」で画面左下のパネルを開閉できます。パネルの背景は半透明で、下に重なった文書が透けて見えます。編集中の文書の縦書き・横書きを切り替えたり、`−` / `+` で文字サイズ・文字幅・行間を調整したりできます。分割表示ではフォーカス中の文書に適用します。カメラ追従をオフにすると、編集やキャレット移動による自動移動を止めます。手動でのズームや文書切り替えは引き続き使えます。これらの調整は保存されません。

## 技術的ショーケース

技術的ショーケースを以下で見ることができます。
WASM & WebGL に変換したものですのでネイティブアプリケーションの動作そのものではありませんが、炊紙の雰囲気の一端を垣間見ることができるでしょう。

https://mitoma.github.io/kashiki2/showcase.html

## インストールやビルドの方法

> [!WARNING]
> 炊紙は現在 Windows でのみ動作を確認しています。  
> Linux や Mac ではビルドのみ行っていますが期待通り動作するかは確認・保障されていません。

### Releases からダウンロード

https://github.com/mitoma/kashiki2/releases から最新のリリースをダウンロードしてご利用ください。  
Windows では動作確認を行っていますが、Linux や Mac では動作確認を行っていません。

### cargo によるインストール

```sh
cargo install --git https://github.com/mitoma/kashiki2.git kashikishi
```

### リポジトリを clone して実行

[mise](https://mise.jdx.dev/) で Rust ツールチェインとビルドキャッシュ（[mr-boxington](https://mr-boxington.jdx.dev/)）を管理しています。

```sh
git clone https://github.com/mitoma/kashiki2.git
cd kashiki2
mise install
mise r kashikishi
```

#### mold linker

Windows、Linux、macOS では、[Cargo 設定](.cargo/config.toml)で mold をリンクに使用しています。
`mise install` により、各 OS に対応した mold がインストールされます。
`mise exec` を使わずに `cargo` を実行する場合は、mold が `PATH` 上に必要です。

#### Windows でのビルドの注意点

Windows x64 の MSVC ターゲットでは、[Cargo 設定](.cargo/config.toml)で `mold-link.exe` を指定しています。
Visual Studio 2022 の [Build Tools](https://visualstudio.microsoft.com/ja/downloads/)（「C++ によるデスクトップ開発」）と [mise](https://mise.jdx.dev/) を用意し、リポジトリのルートで次を実行してください。

```powershell
mise install
mise exec -- cargo run --bin kashikishi --release
```

#### Linux でのビルドの注意点

Linux でビルドを行う際に `libudev` が必要になる場合があります。  
Ubuntu であれば以下のコマンドでインストールできます。

```sh
sudo apt-get install libudev-dev
```

## 使い方

炊紙は起動すると以下のような画面が表示されます。

<img src="doc/assets/startup.png" alt="起動直後" style="width: 30em;">

カテゴリーメモ帳またはタグメモ帳を選択してEnterキーを押してください。
使い方を知りたい場合はカーソルを下に動かしてヘルプを選んでEnterキーを押してください。

カテゴリーメモ帳は従来の JSON 形式で以下に保存されます。

```sh
$HOME/.config/categorized_memos.json
```

タグメモ帳は Markdown ファイル形式で以下の保管庫に保存されます。

```sh
$HOME/kashikishi-docs/
```

タグメモ帳では、作成・検索・一覧・削除に加えて、現在のメモのタイトル・タグを変更できます。操作はコマンドパレットの「タグメモ」アクションから選択してください。検索には `キーワード tag:タグ名` 形式を使用でき、複数のタグはすべて一致するメモに絞り込みます。保管庫と front matter の詳細は [tagbase_memo README](tagbase_memo/README.md) を参照してください。

カテゴリーメモ帳のバックアップファイルは `categorized_memos.[バックアップ日時].json` の形式で都度保存され、炊紙では明示的な削除を行いません。必要に応じてバックアップファイルを適宜削除してください。

どちらのメモ帳も、内容を明示的に保存したい場合は `Ctrl + X` `Ctrl + S` のキーバインドで保存できます。

タグメモ帳は、明示的な保存時およびモード終了時に、保管庫直下の `kashikishi-state.toml` に表示中のメモとその順序、選択中のメモ、検索条件、並び順を保存します。次回タグメモ帳を開くと、その状態を復元します。状態ファイルがない場合は従来どおり全件を表示し、外部で削除されたメモは復元時に除外します。状態ファイルは個人用のため、保管庫の `.gitignore` に自動で追加されます。カーソル位置やカメラ位置は保存しません。

タグメモ帳の保管庫は Git リポジトリとして自動で初期化されます。明示的な保存時とモード終了時に、メモの追加・更新・削除、共有設定、`.gitignore` の変更をコミットします。変更がない場合はコミットを作りません。個人用状態はコミット対象外です。Git のユーザー設定が利用できない場合は `kashikishi <kashikishi@localhost>` を使用します。リモートへの送信は行いません。

## コントリビューション

炊紙はソフトウェアを利用したフィードバックや三次元空間上でテキスト編集するためのアイデアや議論について歓迎します。  
ただし、PullRequestなどソースコードでのコントリビューションについては現在受け付けていません。  
ソフトウェアに改変を加えたい場合は適宜フォークしていただき、ライセンスに従ってご利用ください。

## ライセンス

炊紙は MIT ライセンスの下で公開されています。[ref](LICENSE)

### 利用フォントについて

炊紙はシステムに「UD デジタル 教科書体」が含まれる場合はそちらを優先的に利用します。  
UD デジタル 教科書体が利用できない場合は組み込みのフォントを利用します。  
組み込みのフォントは以下の2点を利用しており、いずれも Open Font License に従った利用に努めています。

#### BIZ UD明朝

読みやすくバランスの良いフォント

https://fonts.google.com/specimen/BIZ+UDMincho/about

#### Noto Emoji

かわいい白黒の絵文字フォント

https://fonts.google.com/noto/specimen/Noto+Emoji
