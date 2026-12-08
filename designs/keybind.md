# キーバインド

キーで呼び出せる操作とデフォルトのキーバインド
論理キーとして扱う
注釈が無い限り設定ファイルから変更できる
macosの場合、CtrlはCmdとする

## ファイル
|操作|キーバインド|説明|
|---|---|---|
|save|Ctrl+S|シーンを保存する|
|save_as|Ctrl+Shift+S|シーンを別名で保存する|
|open|Ctrl+O|新しいシーンファイルを選択するダイアログを表示|
|export|Ctrl+E|シーンをエクスポートする|
|export_as|Ctrl+Shift+E|シーンを別名でエクスポートする|

## カメラ

|操作|キーバインド|説明|
|---|---|---|
|camera_reset|Ctrl+0|注視点、カメラ回転、ズームをリセットする|
|camera_rotate_align_x_positive|Ctrl+1|注視点に対して+X方向にカメラを回転|
|camera_rotate_align_y_positive|Ctrl+2|注視点に対して+Y方向にカメラを回転|
|camera_rotate_align_z_positive|Ctrl+3|注視点に対して+Z方向にカメラを回転|
|camera_rotate_align_x_negative|Ctrl+4|注視点に対して-X方向にカメラを回転|
|camera_rotate_align_y_negative|Ctrl+5|注視点に対して-Y方向にカメラを回転|
|camera_rotate_align_z_negative|Ctrl+6|注視点に対して-Z方向にカメラを回転|
|camera_zoom_in|Plus|カメラを注視点に近付ける|
|camera_zoom_out|Minus|カメラを注視点に近付ける|
|camera_rotate_left|Left|カメラを左側に回転|
|camera_rotate_right|Right|カメラを右側に回転|
|camera_rotate_up|Up|カメラを上側に回転|
|camera_rotate_down|Down|カメラを下側に回転|
|camera_pan_left|A|注視点を視線に対して左に移動|
|camera_pan_right|D|注視点を視線に対して右に移動|
|camera_pan_forward|W|Z座標を維持したまま注視点を視線に対して前に移動|
|camera_pan_back|S|Z座標を維持したまま注視点を視線に対して後ろに移動|
|camera_pan_up|Space|注視点を+Z方向へ移動|
|camera_pan_down|Shift+Space|注視点を-Z方向へ移動|
|camera_orthogonal_toggle|O|射影モードを切り替え|

## その他

|操作|キーバインド|説明|
|---|---|---|
|show_keybind|F1|押下されている間キーバインドをオーバーレイ表示|
|show_cheatsheet|F2|sdfチートシートを別ウィンドウ表示|
|capture|Ctrl+P|ヘッドレス描画モードでwgpuサーフェスをキャプチャ、クリップボードに保存、通知を送信|
|open_settings|Ctrl+,|設定画面を開く|



## アプリ側で実装すべきOS標準のキーバインド
ユーザによるキーバインドの設定はできない
### Linux
### Windows
### macos


