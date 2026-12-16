# キーバインド

キーで呼び出せる操作とデフォルトのキーバインド
論理キーとして扱う
注釈が無い限り設定ファイルから変更できる
macosの場合、CtrlはCmdとする

## ファイル
|操作|キーバインド|説明|
|---|---|---|
|open|Ctrl+O|新しいシーンファイルを選択するダイアログを表示|
|export|Ctrl+E|シーンをエクスポートする シーンを開いて初回の場合は`export_as`として動作する|
|export_as|Ctrl+Shift+E|シーンを別名でエクスポートする 保存パスをファイル選択のダイアログで指定する 初期値はシーンファイルの場所と名前に順ずる 既に存在する場合は警告を出す|

## カメラ

|操作|キーバインド|説明|
|---|---|---|
|camera_reset|Ctrl+0|注視点、カメラ回転、ズームをデフォルトに戻す|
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
|camera_rotate_up|Down|カメラを上側に回転|
|camera_rotate_down|Up|カメラを下側に回転|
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
|capture|Ctrl+P|ヘッドレス描画モードでwgpuサーフェスをキャプチャ、クリップボードに保存|
|open_settings|Ctrl+,|設定画面を開く|



## アプリ側で実装すべきOS標準のキーバインド
ユーザによるキーバインドの設定はできない。ウィンドウマネージャやOSが処理するキーは横取りせず、ウィンドウのクローズ要求などを処理する。

### Linux
- `Ctrl+W`: 現在のウィンドウまたはドキュメントを閉じる。GNOMEの標準的なアプリケーション操作。他のデスクトップ環境では異なる場合がある。
- `Ctrl+Q`: アプリケーションを終了する。GNOMEの標準的なアプリケーション操作。他のデスクトップ環境では異なる場合がある。
- `Alt+F4`: ウィンドウを閉じる。ウィンドウマネージャが処理し、アプリケーションはクローズ要求に応答する。
- `Super`を含むデスクトップ環境固有の組み合わせは予約しない。

### Windows
- `Alt+F4`: アクティブウィンドウを閉じる。OSが処理し、アプリケーションはクローズ要求に応答する。
- `F11`: フルスクリーン
- `Win`を含むOS予約の組み合わせは処理しない。

### macos
- `Command+Q`: アプリケーションを終了する。winitが提供するアプリケーションメニューで処理する。
- `Command+W`: ウィンドウを閉じる。このアプリケーションでは終了する。
- `Command+M`: ウィンドウを最小化する。
- `Command+H`: アプリケーションを隠す。winitが提供するアプリケーションメニューで処理する。
- `Option+Command+H`: 他のアプリケーションを隠す。winitが提供するアプリケーションメニューで処理する。
- `Control+Command+F`: フルスクリーン表示を切り替える。アプリケーションで処理する。
- `Command+Tab`などOS予約の組み合わせは処理しない。


