# EditorOperation / ModelOperation の設計メモ

2026-12-11 時点の検討。現行設計の利点と改善候補をまとめたもので、実装方針の決定ではない。

## 現行設計を残す理由

外部入力は [`Action`](../../stroke_parser/src/lib.rs) にまとまる。名前付きコマンドは
[`ActionProcessorStore`](../../ui_support/src/action/mod.rs) で振り分けられ、編集やモデル操作は
型付きの [`EditorOperation`](../../text_buffer/src/action.rs) /
[`ModelOperation`](../../ui_support/src/layout_engine/model.rs) として
[`World`](../../ui_support/src/layout_engine/world.rs) に渡る。通常はフォーカス先（モーダルがあれば最前面）で処理され、複合モデルは必要に応じて子へ転送する。

この構成なら、操作が増えてもモデルごとにメソッドを追加する必要はなく、各モデルが関心のある操作だけを扱える。
[`Editor::operation`](../../text_buffer/src/editor.rs) では、選択範囲の変更通知や Undo 履歴の処理も共通化できる。
[Iced の `Message` と `update`](https://docs.rs/iced/latest/iced/#the-pocket-guide) も、型付きメッセージを一つの入口で処理する例。

拡張性には「新しいモデルを足す」と「外部から新しいコマンドを足す」の二つがある。前者には型付きの `enum` と共通の受け口、
後者には名前付きの登録方式が向く。キー割り当てや [操作記録・E2E シナリオ](../project.md#操作の記録と-e2e-テスト) で使う
外部の表現と、内部の操作型を同一にする必要はない。万能イベントバスや操作ごとのトレイトに置き換える利点は、現時点では小さい。

## 改善候補

### 1. 処理したかどうかと、更新要求を分ける

最初に見直すならここ。現在、`Model::editor_operation` に戻り値はなく、
`ModelOperationResult::NoCare` は「レイアウト・カメラの更新要求なし」であって「未処理」ではない。
例えば [`TextEdit`](../../ui_support/src/ui/textedit.rs) の `CopyDisplayString` はコールバックを実行したうえで `NoCare` を返し、
[`SingleSvg`](../../ui_support/src/ui/single_svg.rs) は操作を扱わずに同じ値を返す。

結果を「処理した／未対応」と「更新要求なし／再レイアウト／再レイアウト＋フィット」の二軸にすると、
文書末尾でのカーソル移動のように、**処理したが状態は変わらない**ケースも表現できる。
入力を親へ伝播するかどうかは配送側の規則とし、モーダルで未対応だったからといって背後の文書へは流さない。
まず戻り値の意味を明確にし、伝播の変更とは分けて進めるのがよい。

### 2. UI の意図と文書編集の操作は、意味がずれるところだけ分ける

[`SelectBox`](../../ui_support/src/ui/selectbox.rs) や [`TextInput`](../../ui_support/src/ui/text_input.rs) は、
`InsertEnter` を決定、`UnMark` をキャンセルとして解釈する。共通入口を使う利点はあるが、文書編集の名前から UI の挙動を読み取れない。
ここに機能を足すときは、`Confirm` / `Cancel` のような UI の意図と、改行挿入・選択解除のような編集操作を分ける余地がある。
意味が一致している操作まで分割する必要はない。

### 3. OS 依存の副作用は外側で実行する

`Copy(fn(String))` / `Cut(fn(String))` は、操作のデータに実行用のコールバックを含む。
編集側が対象テキストを返し、アプリケーション側がクリップボードへ書き込む形なら、編集ロジックと OS 依存処理・失敗通知を
別々にテストできる。[Elm の Commands](https://guide.elm-lang.org/effects/) や
[Iced の Task](https://docs.rs/iced/latest/iced/struct.Task.html) も、外部処理を更新ロジックから分ける参考になる。
既存の状態更新を純粋関数に書き換える必要はない。Cut については、書き込み失敗時に文書を変更したままにするかを別途決める。

### 4. 単純な転送コマンドは一か所で宣言する

[`edit_processor!`](../../ui_support/src/action/edit.rs) は実装の繰り返しをすでに減らしているが、操作の宣言と既定の登録一覧は別々に更新する。
単に編集操作へ転送するコマンドは「コマンド名 → 操作」の登録表、または宣言と登録をまとめる小さなマクロで足りる。
引数検証や副作用を伴うコマンドには既存の `ActionProcessor` を残す。

まとめると、**入口と型付き操作は維持し、まず「処理済み」と「更新が必要」を区別する**。
その先は、意味の衝突や登録の重複が実際に増えた箇所から手を入れる。
