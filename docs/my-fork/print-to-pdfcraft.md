# 「PdfCraftに出力」プリンター（PdfCraft JA の独自機能）

このフォーク（PdfCraft JA）だけの機能の仕様です。本家 PdfCraft にはありません。

## 目的

Word・Excel・CAD・ブラウザなど、印刷できるソフトから「PdfCraftに出力」を選んで印刷すると、
PDFができてPdfCraftで開くようにする。

## 仕組み

1. Windows標準のドライバー「Microsoft Print To PDF」を使い、
   出力先（ポート）を受け取り用ファイル `C:\PdfCraftPrint\incoming.pdf` にしたプリンター「PdfCraftに出力」を追加する
2. PdfCraftは起動中に `C:\PdfCraftPrint` を監視する。`incoming.pdf` ができて書き込みが終わったら
   （サイズが変わらなくなり、排他的に開けるようになったら）、
   「印刷_YYYYMMDD_HHMMSS.pdf」に名前を変えて `C:\PdfCraftPrint\出力` に移し、新しいタブで開く
3. PdfCraftが起動していないときに印刷された分は、次に起動したときに開く
4. 名前を変えてから開くので、続けて印刷しても前のPDFは上書きされない。
   保存済みのファイルとして開くこと（「新しいウィンドウで開く」が使えるように）

## 設定

- プリンターの追加・削除は PowerShell スクリプトで行う：
  `tools/my-fork/install-pdfcraft-printer.ps1` と `uninstall-pdfcraft-printer.ps1`
  （フォルダ作成、Add-PrinterPort、Add-Printer。管理者として1回だけ実行する。
  スプーラーがそのフォルダに書き込めるよう、必要ならフォルダの権限も設定する）
- 環境設定に「印刷出力を自動で開く」のオン・オフと、監視するフォルダの指定を追加する。標準はオン、`C:\PdfCraftPrint`
- 監視はWindows版だけ。ほかのOSでは設定を出さない

## 実装の方針

- 本家の更新とぶつかりにくいよう、新しいコードはなるべく新しいファイルにまとめ、既存ファイルの変更は最小限にする
- フォルダの監視には、本家にある仕組み（`craft::platform::watch` の `FileWatch` など）が使えるなら使う
- メニューやメッセージは、日本語の画面では日本語で出す（既存の「新しいウィンドウで開く」と同じやり方）

## 確認

- 自動テストを追加する：フォルダにPDFを置くと名前が変わって出力フォルダに移り、開かれること／
  書き込み途中のファイルは開かないこと／設定がオフなら何もしないこと
- 既存のテストが壊れていないことを確かめる
- 終わったらコミットしてmainにプッシュし、GitHub Actions の「My Windows build」を実行する。
  ビルドの完了は見守らなくてよい
- 最後に、プリンターを追加する手順（スクリプトの実行方法）を、GitHubに不慣れな人向けに日本語で説明する
