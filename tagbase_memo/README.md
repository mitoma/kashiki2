# tagbase_memo

Markdown ファイルと YAML front matter で管理する、タグベースのメモ保管庫。
炊紙の GUI には依存せず、ローカルファイルシステム上で動作します。

## 利用例

```rust,no_run
use tagbase_memo::{Result, SortOrder, TagbaseMemo};

# fn main() -> Result<()> {
# let directory = tempfile::tempdir().unwrap();
# let root = directory.path();
let repository = TagbaseMemo::new(root)?;
let memo = repository.create_memo()?;
let updated = repository.update_memo(&memo.id, |content| {
    content.title = Some("開発メモ".to_owned());
    content.text = "今日の作業内容".to_owned();
    content.tags.push("todo".to_owned());
})?;
assert_eq!(repository.get_memo(&memo.id)?, updated);

let results = repository.search("作業 tag:todo")?;
assert_eq!(results.len(), 1);
let chronological = repository.list_memos_with_order(SortOrder::Asc)?;
assert_eq!(chronological.len(), 1);

repository.delete_memo(&memo.id)?;
# Ok(())
# }
```

`TagbaseMemo::new(root)` は保管庫ルートを受け取ります。必要なディレクトリと
`kashikishi-tagbase-settings.toml` がなければ作成し、既存設定が不正な場合は
上書きせずエラーを返します。設定は開くときに読み込み、`settings()` で参照できます。
設定ファイルを外部で変更した場合は保管庫を開き直します。
保管庫ルートに Git リポジトリがなければ初期化し、既存の場合は履歴を引き継ぎます。
親ディレクトリの Git リポジトリは使用しません。Git 操作は libgit2 で行うため、
外部の Git コマンドのインストールは不要です。

## データと API

- メモは `memos/YYYY-MM/YYYY-MM-DD-NNN.md` に保存します。連番は既存の最大値の次から
  最低3桁で採番し、1000以降も使用できます。既存ファイルは上書きしません。
- `Memo` は相対パスの `id`、`created_at`、`updated_at`、`content` を持ちます。
  日時の型と `with_clock` に渡す時計の戻り値は `jiff::ZonedDateTime` です。
  `MemoContent` の `title`、`tags`、`text` が編集対象です。
  更新クロージャには内容だけを渡し、ID と日時はライブラリで管理します。
- `get_memo` は指定 ID のメモを直接取得します。非表示タグを持つメモも取得可能です。
- `create_memo` は空の無題メモを永続化し、既定タグ `scratch` を付けます。
  タグ候補は制約ではなく、既定タグも作成後に削除できます。
- `update_memo` はディスクから最新のメモを読み、内容が変更された場合のみ更新日時と
  ファイルを更新します。更新後の `Memo` を返し、本文の先頭・末尾空白は保持します。
- `delete_memo` はファイルを削除します。存在しない ID への操作はエラーです。
- `list_memos`、`search`、`filter_by_tags` は作成日時の降順で返します。
  それぞれの `_with_order` 版で `SortOrder::Asc` / `Desc` を指定できます。
  同じ日時のメモはファイル名の昇順、同じファイル名の場合は ID の昇順です。
- 保管庫内の相対パスが ID です。外部で名前を変えたファイルは別の ID として扱います。
  メモファイルは `memos/` 配下から再帰的に取得し、拡張子 `.md` 以外は無視します。
  親ディレクトリ参照、絶対パス、保管庫内のシンボリックリンクは拒否します。

front matter の必須項目は `created_at`、`updated_at`、`tags` です。
日時は UTC オフセット付き RFC 3339 形式で、タイムゾーン名は書き込みません。既存のメモファイルはそのまま読み込めます。
無題は `title` の省略、タグなしは `tags: []` で表します。
LF / CRLF を読み込み、保存時は front matter を LF で再生成します。
閉じ区切り直後の空行を1行だけ front matter と本文の区切りとして扱い、それ以降は本文として保持します。

## 検索クエリ

| 入力 | 動作 |
|---|---|
| `作業` | タイトル・本文の部分一致検索 |
| `作業 tag:todo tag:scratch` | キーワードと両タグの AND 検索 |
| `"my phrase"` | 空白を含む文字列を一つのキーワードとして検索 |
| `"tag:example"` | タイトル・本文の文字列 `tag:example` を検索 |
| `tag:"my tag"` | 空白を含むタグ名で絞り込み |
| `tag:"tag:example"` | タグ名 `tag:example` で絞り込み |
| `tag:archive` | 通常非表示の `archive` メモを明示して検索 |
| 空文字・空白のみ | `default_tag` で絞り込み |

キーワードは Unicode の小文字化による大文字・小文字を区別しない比較で、複数キーワードは
AND 条件です。タグは大文字・小文字を区別する完全一致です。
引用符内の `\"` と `\\` はそれぞれ引用符とバックスラッシュを表します。
閉じていない引用符、不正なエスケープ、空の引用文字列、値のない `tag:` は
`Error::InvalidQuery` を返します。

`filter_by_tags(&[])` も `default_tag` で絞り込みます。キーワードだけの検索には
既定タグの条件を追加しません。タグによる制約なしで眺める場合は `list_memos` を使用します。

`invisible_tag`（既定値 `archive`）を持つメモは一覧・検索・絞り込みから除外します。
そのタグをクエリまたはタグ絞り込み API で指定したときだけ表示対象となり、ほかの条件も適用します。

`filter_tag_candidates()` は設定で定義したタグ（既定・非表示タグを含む）と、保管庫内の
メモで使われているタグ（非表示メモも含む）を集め、重複を除いてタグ名の昇順で返します。

## 個人用状態

`TagbaseState` は、保管庫直下の `kashikishi-state.toml` の読み書きを提供します。
絞り込みタグ、並び順、表示中のメモ ID と順序、検索クエリ、選択中のメモ ID を保持します。

```rust,no_run
use tagbase_memo::{Result, TagbaseMemo, TagbaseState};

# fn main() -> Result<()> {
# let directory = tempfile::tempdir().unwrap();
let repository = TagbaseMemo::new(directory.path())?;
let memo = repository.create_memo()?;
let mut state = TagbaseState::load(repository.root())?.unwrap_or_default();
state.set_query("tag:todo".to_owned(), &repository.settings().default_tag)?;
state.open_files = vec![memo.id.clone()];
state.focused_file = Some(memo.id.clone());
state.save(repository.root())?;
assert!(repository.commit()?);
assert!(!repository.commit()?);

let restored = TagbaseState::load(repository.root())?.unwrap();
assert_eq!(restored.restore_memos(&repository)?, vec![memo]);
# Ok(())
# }
```

`load` はファイルがない場合に `Ok(None)`、読み取りや解析に失敗した場合にエラーを返します。
`save` は一時ファイル経由で保存し、既存の `.gitignore` を保持しつつ状態ファイルを除外対象に追加します。
`restore_memos` は保存済み ID の順序でメモを取得し、削除済みのファイルだけを除外します。
空の `open_files` は何も開いていない状態として扱い、検索条件は再適用しません。

状態の型と永続化はライブラリの責務ですが、画面からの状態収集、保存タイミング、
読み込んだ状態の画面への適用は利用側で管理します。
`TagbaseMemo::new` は個人用状態を自動では読み書きしません。

## Git 履歴

`TagbaseMemo::commit()` は `memos/` 配下、`kashikishi-tagbase-settings.toml`、
`.gitignore` の追加・更新・削除を一つのコミットに記録します。
変更があれば `Ok(true)`、変更がなければ空コミットを作らず `Ok(false)` を返します。
メモの作成・更新・削除 API はファイルへの永続化のみを行い、自動コミットはしません。
利用側が本文と個人用状態を保存した後に `commit()` を呼び出してください。
炊紙では明示的な保存時およびタグメモモード終了時に呼び出します。

`kashikishi-state.toml` はコミット対象外です。既に追跡されている場合は、
ローカルのファイルを残して以後の追跡から外します。過去の履歴は書き換えません。
対象外のファイルとそのステージ済み内容はコミットに含めず、インデックス上でも保持します。
対象ファイルについては、ステージ済みの内容ではなく保存後のファイル内容を記録します。

コミットには Git のユーザー設定を使用し、利用できない場合は
`kashikishi <kashikishi@localhost>` を使用します。ユーザー設定自体は変更しません。
コミットメッセージは `メモを保存 <保存日時>` です。
マージ中やインデックスに競合がある場合は自動コミットせずエラーを返します。
Git 操作に失敗しても、既にファイルに保存したメモは残ります。
リモートとの push / pull、コミット署名、Git フックの実行は行いません。

## 保存と制限

一時ファイルへの書き込み・同期後、ファイルを置き換えて保存します。
I/O エラー、設定や front matter の解析エラー、Git 操作のエラーはパスを含む `Error` で返します。
不正なメモを黙って読み飛ばすことはしません。

外部更新との競合検出、複数プロセスの同期、カーソル・カメラ位置の保存、旧形式からの移行は
対象外です。外部更新を上書きする可能性があります。

詳細は [設計メモ](../doc/memo/tagbase_memo.md) を参照してください。
