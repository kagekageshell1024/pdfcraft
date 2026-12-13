# PdfCraft JA

PdfCraft JA は、[PdfCraft](https://github.com/storytold/pdfcraft)（ArtCraft チーム作）をもとにした、個人用の改変版の
PDF ビューアー・エディターです。日本語での利用と、図面の PDF を画面でくっきり見ることに向けた変更を加えています。

- ArtCraft チームが作ったものでも、ArtCraft チームがサポートしているものでもありません。
  このフォークについての質問や不具合の報告を、本家 PdfCraft や ArtCraft のコミュニティに送らないでください。
- 本家 PdfCraft の機能と使い方は、[本家のリポジトリ](https://github.com/storytold/pdfcraft)を見てください。

## このフォークで加えたもの

- 日本語のヘッダー・フッター・透かし
- 注釈の線種と雲形（[docs/my-fork/line-styles.md](docs/my-fork/line-styles.md)）
- 「PdfCraftに出力」プリンター（[docs/my-fork/print-to-pdfcraft.md](docs/my-fork/print-to-pdfcraft.md)）
- 画面表示の調整（環境設定 › 外観）
  - 文字と線をくっきり表示（[docs/my-fork/crisp-display.md](docs/my-fork/crisp-display.md)）
  - サブピクセル表示・輪郭を強調（[docs/my-fork/sharper-display.md](docs/my-fork/sharper-display.md)）
  - 細い線を画素にそろえる・小さい文字を少し太く・文字を画素に合わせる（ヒンティング）
    （[docs/my-fork/drawing-display.md](docs/my-fork/drawing-display.md)）
- アプリ名「PdfCraft JA」、exe 名 `pdfcraftJA.exe`

## ビルド

GitHub Actions の「My Windows build」で Windows 用の exe を作ります。できた exe は、その実行結果の
Artifacts › `pdfcraftJA` からダウンロードできます。開発の手順は [docs/development.md](docs/development.md) にあります。

本家の更新を取り込むときの注意は [docs/my-fork/upstream-sync.md](docs/my-fork/upstream-sync.md) にあります。

## ライセンス

- コードは本家と同じく MIT または Apache-2.0 です（[LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)）。
- ArtCraft の名前とロゴ（`docs/brand/`）は ArtCraft チームの商標で、このライセンスに含まれません
  （[docs/brand/LICENSE-brand.txt](docs/brand/LICENSE-brand.txt)）。改変版である PdfCraft JA のアプリは、
  ArtCraft のロゴ・名前や、ArtCraft のコミュニティへのリンクを表示しません。
