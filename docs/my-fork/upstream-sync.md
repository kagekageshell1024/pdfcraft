# 本家（storytold/pdfcraft・craft-libs）を取り込むときの注意

このフォークは、本家とちがうところがいくつかあります。本家の更新を取り込むときは、次を確認してください。

## 1. 描画部（hayro）はこのフォークの写しを使っている

- 描画部は、本家が使う共有ライブラリ craft-libs の `vendor/hayro` を、`vendor/hayro` に写したものです。
  写した元は craft-libs の rev `9888a585552d872ec94734daf064f96a0a25c41e` です。
- ルートの `Cargo.toml` の `[patch.crates-io]` で `hayro = { path = "vendor/hayro" }` にしています。
  本家では、ここが `hayro = { git = "https://github.com/storytold/craft-libs", rev = "…" }` です。
- 写しに加えた変更（図面向けの画面表示、[drawing-display.md](drawing-display.md)）:
  - `vendor/hayro/src/screen.rs`、`vendor/hayro/src/hint.rs`、`vendor/hayro/src/pixel_glyphs.rs`（新しいファイル）
  - `vendor/hayro/src/lib.rs` の `mod screen;`、`mod hint;`、`mod pixel_glyphs;` と `pub use screen::…`
  - `vendor/hayro/src/stencil_shrink.rs`（新しいファイル）と `lib.rs` の `mod stencil_shrink;`、`renderer.rs` の `draw_image` の
    `Paint::Color` の先頭の呼び出し。複合機の「コンパクトPDF」のように数千万画素の白黒マスク画像を何枚も重ねたページで、
    マスクを先に整数分の1へ平均してから色を付けます（本家は元の大きさのまま色の画像を作るので、1ページに数秒かかります）
  - `vendor/hayro/src/stage_clock.rs`（新しいファイル）と `lib.rs` の `mod stage_clock;`、`lib.rs` の `render_into` と `renderer.rs` の
    2つの `draw_image` にある `clock.lap(…)` の呼び出し。描画の段階ごとの時間をログに出します。ふだんは何も出さず、
    `RUST_LOG=info,hayro::stage_clock=debug` で起動したときだけ出ます（遅いページの原因を調べるためのものです）
  - `vendor/hayro/src/renderer.rs` の `PdfCraft JA patch` と書いた9か所（`set_stroke_properties` の2か所、`stroke_path` の2か所、
    `fill_path` の1か所、`draw_rect` の1か所、`fill_glyph` の3か所）
  - `vendor/vello_cpu/src/coverage.rs`（新しいファイル）と、`vendor/vello_cpu/src/lib.rs`・`src/dispatch/single_threaded.rs` の
    `PdfCraft JA patch` と書いた部分（文字と細い線を濃く。`vendor/vello_cpu` は本家の PdfCraft にもある写しなので、
    本家がここを変えたら、この部分を当て直します）
  - `vendor/hayro/Cargo.toml` の `[dependencies.skrifa]`（`hint.rs` が使います。hayro-interpret と同じ版にそろえます）と、
    `Cargo.lock` の `hayro` の項目の `"skrifa 0.47.0"`

### 本家の更新を取り込むときにすること

1. **craft-libs の rev が変わったか確かめる:** 本家の `Cargo.toml` の `[patch.crates-io]` にある rev が変わったかを見ます。
   - 変わっていなければ、描画部については何もしなくてかまいません。
2. **変わっていたら、描画部を写し直す:**
   1. 新しい rev の craft-libs から `vendor/hayro` を写し直します（`Cargo.toml`、`Cargo.toml.orig`、`LICENSE-*`、`README.md`、
      `SOURCE.json`、`src/lib.rs`、`src/renderer.rs`、`examples/render.rs`）。
   2. 上の変更をもう一度入れます。`screen.rs`、`hint.rs`、`pixel_glyphs.rs` はそのまま戻せます。`lib.rs` と `renderer.rs` は、`PdfCraft JA patch` の
      部分を当て直します。
3. **取り込み時の衝突を解く:** 本家の `Cargo.toml` は hayro を git から読む形のままなので、取り込むと衝突することがあります。
   - `hayro` の行は `path = "vendor/hayro"` のまま残し、ほかの行（`hayro-interpret` など）は本家の新しい rev にそろえます。
4. **チェックの rev をそろえる:** `xtask/src/pdf_deps.rs` の `SHARED_REV` を新しい rev にそろえます。
   - このファイルは、hayro がフォークの写し（`vendor/hayro`）から来ることを確かめるように変えてあります。
5. **`Cargo.lock` を確かめる:** `hayro` の項目には `source` の行がありません（写しを使うため）。
   - 本家の `Cargo.lock` を取り込むと `source = "git+…"` が戻ることがあるので、その行は消します。
6. **ビルドとテストで確かめる:** ビルドとテスト（CI）が通ることを確かめます。
   - 描画部のテストは `crates/render/src/lcd_tests.rs` です。
   - 画面側のテストは `crates/ui-egui/src/canvas/sharper_tests.rs` です。

### 読み取り部（hayro-interpret）も写しを使っている

- ページの中身を読む部品は、craft-libs の `vendor/hayro-interpret` を `vendor/hayro-interpret` に写したものです（同じ rev）。
  写したのは `src/`、`assets/`、`examples/`、`Cargo.toml`、`Cargo.toml.orig`、`LICENSE-*`、`README.md`、`SOURCE.json` で、
  改行は元のまま（LF）です。Windows で写すと改行が CRLF に変わることがあるので、写したあとに元と同じか確かめます
  （`git hash-object --no-filters` の値が、craft-libs 側の `git ls-tree` の値と同じになります）。
- ルートの `Cargo.toml` の `[patch.crates-io]` で `hayro-interpret = { path = "vendor/hayro-interpret" }` にしています。
  `Cargo.lock` の `hayro-interpret` の項目には `source` の行がありません。
- 変えたところ（複合機の「コンパクトPDF」を拡大したときの描き直しを速くするため）:
  - `vendor/hayro-interpret/src/packed_mask.rs`（新しいファイル）と `lib.rs` の `mod packed_mask;`。400万画素以上の白黒マスク画像を、
    展開したあと1画素1ビットに詰めてメモリに覚えます。置き場はアプリ全体で1つ、上限は256MBで、古く使ったものから捨てます。
    その文書を描いた読み取り用の覚え書き（`InterpreterCache`）がすべてなくなると、その文書のマスクも消えます。ディスクには書きません。
  - `cache.rs` の `PdfCraft JA patch` と書いた2か所（`DecodedImageCacheInner::packed_user` と `DecodedImageCache::packed_user`）。
  - `x_object.rs` の `PdfCraft JA patch` と書いた2か所（`shared_stencil_key` と、`decoded_mask` の先頭の呼び出し）。
  - 本家は、展開した画像を読み取り用の覚え書きごとに64MBまで覚えます。数千万画素のマスクは1枚でほぼ64MBあるので、
    1枚入るたびにほかが全部捨てられ、描くたびにページ全体を展開し直していました。
- 写しに入っている `assets/` のフォント14個と色の定義ファイル1個は、`ATTRIBUTION.toml` に `[[asset]]` として足してあります
  （`ATTRIBUTION.md` にも同じ行があります）。本家にもともとある `[[bundled]]` の項目はそのままです。
  本家が勧める「フォントは craft-fonts に置く」からは外れますが、依存ライブラリが組み込んでいたものと同じファイルの写しです。
- `xtask/src/pdf_deps.rs` は、hayro-interpret がフォークの写しから来ることを確かめるように変えてあります。
- テスト: `crates/render/src/raster/tests/shared_stencil_masks.rs`（`tests.rs` の `mod shared_stencil_masks;`）。
- craft-libs の rev が変わったら、新しい rev の `vendor/hayro-interpret` を写し直して、上の `PdfCraft JA patch` を当て直します。
  `packed_mask.rs` はそのまま戻せます。`assets/` のファイルが変わっていたら、`ATTRIBUTION.toml` の `sha256` を直します。
  本家の `Cargo.toml` と `Cargo.lock` を取り込むと `hayro-interpret` が git から読む形に戻るので、上の形に直します。

### ページ一覧の部品（craft-pages）も写しを使っている

- 「ページを整理」と「ページ」パネルのページ一覧の部品は、craft-libs の `crates/pages` を `vendor/craft-pages` に写したものです
  （同じ rev、`tests/` は写していません）。
- ルートの `Cargo.toml` の `[patch."https://github.com/storytold/craft-libs"]` で `craft-pages = { path = "vendor/craft-pages" }`
  にしています。`Cargo.lock` の `craft-pages` の項目には `source` の行がありません。
- 変えたところ: `vendor/craft-pages/src/ui/thumbnails.rs` の `PdfCraft JA` と書いた部分（`PageThumbnails::document` と、
  絵を文書とページで覚える `DocPage`）。左右に分けた2つの文書を両方「ページを整理」にしても、絵が入れ替わり続けないようにするためです。
  アプリ側は `crates/ui-egui/src/canvas/organize.rs` と `crates/ui-egui/src/panels/pages.rs` の `.document(…)`。
- テスト: `crates/ui-egui/tests/it/split_view.rs` の `organize_in_both_panes_keeps_each_documents_pictures`。
- もう1つ変えたところ: `vendor/craft-pages/src/ui/view/pictures.rs` の `PdfCraft JA patch` と書いた部分（`pixel_for_pixel`）。
  ページの絵がページの画面での大きさと1画素半以内なら、縮めずに1画素ずつそのまま貼ります
  （[drawing-display.md](drawing-display.md) の「画面の画素数ぴったりで描く」）。
- craft-libs の rev が変わったら、新しい rev の `crates/pages` を写し直し（`Cargo.toml` は `Cargo.toml.orig` として置き、
  `Cargo.toml` はこのフォークのものを残して rev だけそろえる）、`thumbnails.rs` の `PdfCraft JA` の部分を当て直します。
  本家が同じ問題を直していたら、写しをやめて patch の行を消してかまいません。

## 2. ほかに本家とちがうところ

本家と同じファイルにこのフォークが手を入れたところには、`PdfCraft JA` と書いたコメントがあります。
取り込みで衝突したら、そのコメントを目印に、このフォークの変更を残してください。

主なもの（`docs/my-fork/` に説明があります）:

- 文字と線をくっきり表示・サブピクセル表示・輪郭を強調・図面向けの表示（`crates/ui-egui/src/canvas/crisp.rs`、`sharper.rs`、
  `crates/render/src/lcd.rs`）、画面の画素数ぴったりで描く処理（`crates/ui-egui/src/canvas/pictures.rs` の `on_screen`、
  `crates/ui-egui/src/canvas.rs` の `DocPages::new(…)…on_screen(…)`）
- 拡大のたびに同じページを2回描いていたのを止める処理: `crates/ui-egui/src/canvas/picture_wait.rs`（新しいファイル）、
  `canvas.rs` の `mod picture_wait;` と `.waking(ui.ctx())`、`pictures.rs` の `waking`・`waits_for_fitted` と描画ジョブ先頭の
  `picture_wait::replaced(…)`。拡大した直後の1回目の依頼は、ページの新しい大きさをまだ知らないので丸めた大きさになり、
  次のフレームでぴったりの大きさの依頼に置き換わります。1回目を描き切ってから捨てていたので、1回目は少し待ち、
  置き換えの依頼が来たら描かずにやめます。本家が `pictures.rs` の `render_page` を変えたら当て直します
- 線種と雲形（`crates/annot/src/line_style.rs`）
- 「PdfCraftに出力」プリンター（`print-to-pdfcraft.md`）。保存せずに開く切り替えは `print_intake.rs` と、
  `dialogs/preferences.rs` の `ROW_KEEP` の1行。自動起動は `tools/my-fork/install-pdfcraft-printer.ps1` の予約タスク
- 日本語のヘッダー・フッター・透かし（`crates/edit/src/marks.rs`、`apply.rs`）
- 「PDFを編集」で、ページに直接描かれた線・四角・塗りを選ぶ、動かす、コピーする、消す
  （`crates/edit/src/objects/shapes.rs`、`crates/ui-egui/src/tools/object_ui/shapes.rs`。種類は `ObjectKind::Shape`）。
  本家は画像・まとまった図・文字だけを対象にします。線を描く命令は `checked_streams` の上限 100,000 とは別に数えます
- 「PDFを編集」で打った日本語が□や空白になるのを防ぐ（`crates/fonts/src/pdf/blank_glyphs.rs`、
  `crates/ui-egui/src/tools/edit_text_ui/layout.rs` の `own_faces`）
- Windows が「インターフェイスがサポートされていません」と答えた印刷を、ページを画像にして送り直す
  （`crates/engine/src/print_retry.rs`、`crates/engine/src/spooler.rs` の `drawn_as_pictures`）
- 選択中のオブジェクトの縁取りをページの上に描く（`crates/ui-egui/src/tools/object_ui.rs` の `object_controls`）。
  本家は大きさゼロの場所に描くので何も表示されません。図形は太めの破線で示します（`object_ui/shapes.rs` の `selected_outlines`）
- 文字の並び（`TJ`）の最後の数値がペンを戻すだけのとき、その並びの枠を最後の文字の終わりまでにする
  （`crates/edit/src/text/closing_gap.rs`、`interp.rs` の `show_text` から呼ぶ）。本家はペンの位置までを枠とするので、
  段落の幅が1文字分狭くなり、入力中の表示で各部分の文字が詰まって重なります
- 入力中の下書きの測定を、測定に時間がかかるページでは入力が止まってから行う
  （`crates/ui-egui/src/tools/edit_text_ui/draft_pace.rs`、`background.rs` の `prepare` から呼ぶ）。
  本家は1文字ごとに下書きを文書の写しに書き込んで測るので、中身の大きいページでは1文字ごとに待たされます
- 入力中の表示でも、シフトJISで書かれた「明朝」を明朝体として扱う（`edit_text_ui/layout.rs` の `face_style`）
- 画像が縦に積み重なったページ（帯に分けて保存されたスキャン）を、段に分けて複数スレッドで同時に描く
  （`crates/render/src/raster/bands.rs`、`raster.rs` の `render_page` から呼ぶ）。本家は1ページを1スレッドで描くので、
  帯の画像を順に展開する時間がそのままかかります。段ごとの設定は `InterpreterSettings` の項目を1つずつ写して作るので、
  本家が `InterpreterSettings` に項目を足すと `bands.rs` がコンパイルエラーになります。そのときは足された項目も写してください
- 回転したページ（`/Rotate`）に足した引き出し線つきテキストの文字を、表示の向きに合わせて描くこと（`/PCTextRotate` を
  引き出し線つきテキストにも書く。`crates/annot/src/create.rs`、`crates/annot/src/appearance.rs` の `draw_free_text`、
  `crates/ui-egui/src/tools/comments/composer.rs`、テストは `crates/annot/src/callout_turn_tests.rs`）。本家は
  「引き出し線つきテキストは回さない」としているので、衝突したらこのフォークの側を残してください。
- 文字を打ち替えた行の字幅を、行末の位置調整（`TJ` の最後の数値）を除いて測る（`crates/edit/src/text_regions/drawn_width.rs`）。
  本家はペンの最終位置までを行の幅とするので、短い見出しに文字を足すと行全体が細く潰れます
- シフトJISで書かれた「明朝」のフォント名を明朝体と判定する（`crates/edit/src/text/japanese_names.rs`）
- 「PDFを編集」の間、ページの画像一覧と入力用フォントを文書が変わるまで使い回す（`crates/engine/src/page_reads.rs`。
  `Document::page_images` と `text_editor_fonts` がこれを通る）。本家は画面を描くたびに読み直すので、
  図面のように中身の多いページでは操作のたびに 0.3 秒ほど待たされます
- 選んだ注釈（テキストボックス・図形）の拡大縮小を、枠の辺全体と角のまわりで始められるようにする
  （`crates/ui-egui/src/tools/comments/grab.rs`。`tool.rs` の `press_annotation`・`cursor` と `bridge.rs` の `parts`、
  `canvas.rs` から使う）。本家は8つの点から3ポイント以内だけが拡大縮小で、矢印は8ポイント以内で出るので、
  矢印が出ていても移動になることがあります。craft-libs は変えていません
- 「PDFを編集」の枠を、辺の少し内側からも拡大縮小できるようにする（画像は `edit_text_ui/image.rs` の
  `with_edge_band`、追加した文字は `content_ui/sides.rs` の左右の辺 `Owner::AddedSide`）。
  入力中・選択中の段落は、枠の左右をドラッグすると幅が変わる（`object_ui.rs` の `widens`・`stretched`、`edit_text_ui.rs` の `rewrap_to`）。本家は枠のどこを引いても移動なので、本家のテスト
  `an_open_paragraphs_frame_takes_the_box_beside_its_text` のカーソルの確認は書き直しています
- 「PDFを編集」で枠ごと選んだ文字（複数も可）の色とサイズをまとめて変える（`crates/engine/src/text_look.rs` の
  `Edit::RestyleText`、`crates/ui-egui/src/panels/text_look.rs`）。選んだテキストボックスの色とサイズも、左の欄の
  「プロパティ」で変えられる（同じファイルの `comment_section`、`panels/tools.rs` の `left_panel` から呼ぶ）
- 文字の色を変えるとき、輪郭の色も変える（`crates/edit/src/text/interp.rs` の `TextState::recolour`、`rewrite.rs` と
  `text_regions/styled.rs` から使う）。塗りと輪郭を同じ色で重ねて太字にした文字は、本家では輪郭が元の色で残ります
- 操作まわりの直し（どれも `crates/ui-egui/src/` の `PdfCraft JA` と書いた部分）:
  - 検索バーの上下ボタンと F3・Ctrl+G（`commands.rs` の `find.next`・`find.previous`）
  - 文書にヘッダーとフッターが1つだけのとき、「更新」は全ページを対象にする（`dialogs/marks_ui.rs` の `reach_every_page`）。
    本家は、もとのページだけを対象にします（#5785）。本家のテスト `update_applies_to_a_marks_own_pages_until_the_range_is_changed`
    は、ヘッダーが2つある場合に書き直しています
  - Esc でツールを解除し、進行中の処理を止める（`app/keys.rs` の `escape_puts_the_tool_down`・`escape_stops_a_job`、
    `tools/comments/tool.rs` の `leaves`、`tools/measure_ui.rs`）。「PDFを編集」も Esc で終わる（`escape_leaves_edit`。
    選択の解除が先で、1回に1つずつ）
  - しおりをドラッグで移動する（`panels/bookmarks.rs` の `landing`、`panels/bookmark_moves.rs`、`editing.rs` の `A::Move`）
    - 子のないしおりの中にも落とせる（`panels/bookmarks.rs` の `taking_drops`）
    - 複数のしおりを選んで、まとめて移動・インデント・削除する（`panels/bookmark_list.rs` と `panels/bookmark_moves.rs`。本家の `BmAction::MoveUp`・`MoveDown`・`Indent`・`Outdent` は `BmAction::Move` にまとめた）
  - Delete キーで、選んだしおりを削除する（`panels/bookmarks.rs` の `doomed`、`panels/bookmark_moves.rs` の `deleted`、`editing.rs` の `rearrange_bookmarks`）
  - しおりの名前欄を、何も入力せずに離れたときも閉じる（`panels/bookmark_list.rs` の `close_left_name_field`。craft-libs 側で直ったら外す）
  - 文字を選んで Ctrl+B を押すと、その文字がしおりの名前になる（`canvas/bookmark_title.rs`、`editing.rs` の `A::New`）
- アプリ名「PdfCraft JA」、exe 名 `pdfcraftJA.exe`（`.github/workflows/my-windows-build.yml`）
- アプリのアイコン（`assets/app-icon/pdfcraft.ico` と `hicolor/` の PNG）。元の絵は `assets/app-icon/pdfcraft-ja-1024.png` で、
  `assets/app-icon/make-ja-icons.py` で作り直せます。本家がアイコンを変えたら、この2種類は本家のものを取り込まず、
  `ATTRIBUTION.toml`・`ATTRIBUTION.md`・`LICENSES.toml` の記録もこのフォークのものを残します
- ArtCraft のロゴ・名前・コミュニティへのリンクを外したこと（改変版では外す決まりです。`docs/brand/LICENSE-brand.txt`）
  - タイトルバーの Discord ボタン（`crates/ui-egui/src/chrome.rs`）
  - ヘルプメニューと「バージョン情報」の Discord・PdfCraft の Web ページ・ArtCraft の Web サイトへのリンク
    （`crates/engine/src/commands.rs` の `help.discord`・`help.app_page`・`help.website`、`crates/engine/src/links.rs` の
    `LINKS`、`crates/ui-egui/src/menus.rs` の `HELP`、`crates/ui-egui/src/dialogs/about.rs`）
  - ホーム画面の ArtCraft コミュニティの案内（`crates/ui-egui/src/home.rs` の `community_card`）
  - CLI の表示（`apps/pdfcraft-cli/src/main.rs`）と MCP の `websiteUrl`（`crates/automation/src/mcp.rs`）
  - `README.md` は、このフォーク用に書き直したものです。取り込みで衝突したら、このフォークの `README.md` を残してください。
  - 本家がタイトルバーやメニューに ArtCraft へのリンクやロゴを新しく足していないかも確かめてください。
