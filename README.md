# Trifolae

*icon goes here...*

SDF+CSG parametric CAD

![bontan](assets/bontan.png)
```rhai
smoothness(1,||{
    intersetcion(2,[
        circle(10).move([5,0]).rotate_extrude().color("#fc28").shell(1)+
        (
            circle(8).move([0,-4])*
            circle(8).move([0, 4])
        )
        .move([-7,0]).linear_extrude(1)
        .bend([0.04,-0.04,0]).rotate([0,PI()/8,0]).move([0,0,10])
        .color("#183c"),
        cube(50).move([0,-40/2,0]).color("#f44")
    ])
});
```

OpenAI Codexによる実装

SDF仕様: [`designs/sdf.md`](designs/sdf.md)
実装方針メモ: [`DESIGN.md`](DESIGN.md)

## 特徴
- Signed Distance Field ( SDF 符号付き距離関数 ) によるモデリング
	- [OpenSCAD](https://openscad.org/)風のAPI
	- 滑らかなブーリアン演算
	- スクリプト言語`Rhai`による記述
- フルGPUリアルタイムプレビュー
	- wgpu
	- レイマーチングによるレンダリング
	- 半透明描画に対応
- ポリゴン形式のエクスポート
	- stl (binay)
	- wavefront obj
- ヘッドレスキャプチャ

## 用途
- 3Dプリント
- 

## ギャラリー

![bontan](assets/bontan.png)
```rhai
smoothness(1,||{
    intersetcion(2,[
        circle(10).move([5,0]).rotate_extrude().color("#fc28").shell(1)+
        (
            circle(8).move([0,-4])*
            circle(8).move([0, 4])
        )
        .move([-7,0]).linear_extrude(1)
        .bend([0.04,-0.04,0]).rotate([0,PI()/8,0]).move([0,0,10])
        .color("#183c"),
        cube(50).move([0,-40/2,0]).color("#f44")
    ])
});
```

![obje](assets/obje.png)
```rhai
intersection(1,[
    cylinder(20,70).move([0,0,70/2]),
    smoothness(10,||{
        sphere(10).move([0,0,45]).color("#fea4")+
        cube([15,15,15])
            .rotate([PI()/4,acos(sqrt(2.)/sqrt(3.)),0]).move([0,0,20])
            .color("#6ca8")+
        cylinder(15.,4).move([0,0,2]).color("#48f")
    })
]);
```

## 詳細

以下Codexによる解説

長さの単位はmm、座標系は右手系で+Zが上です。Rhaiで使用できる形状・操作は[SDF仕様](designs/sdf.md)を参照してください。

### 起動とシーン

RustとCargoでビルドします。GUIプレビューと画像出力にはwgpuを利用できるGPUが必要です。

```sh
cargo run --release
```

引数なしで起動すると、既定の球体シーンを背景にWelcomeダイアログを表示します。`Open`で既存の`.rhai`ファイルを開き、`New`で現在のシーンを複製したファイルを作成します。シーンの境界に合わせて注視点とズームを調整します。ファイルパスを渡すと、そのシーンを直接開きます。

```sh
cargo run --release -- examples/part.rhai
```

開いているファイルは約200ms間隔で確認されます。変更後のスクリプトが有効ならプレビューへ反映し、新旧の形状を約0.1秒で補間します。構文エラー時は直前に表示できたシーンを維持し、エラーをログへ出します。

### 操作

|入力|操作|
|---|---|
|マウス左ドラッグ|カメラ回転|
|マウス右ドラッグ|注視点の移動|
|ホイール|ズーム|
|トラックパッドのパン／スクロール|カメラ回転|
|トラックパッドのピンチ|ズーム|
|タッチ1本指ドラッグ|カメラ回転|
|タッチ後0.8秒以内に始めた1本指ドラッグ|注視点の移動|
|タッチ2本指ピンチ|ズーム|

`Ctrl`はmacOSでは`Command`です。

|キー|操作|
|---|---|
|Ctrl+O|シーンを開く|
|Ctrl+N|新規シーンを作成|
|Ctrl+E|STLまたはOBJを書き出す|
|Ctrl+Shift+E|書き出しダイアログを開く|
|Ctrl+P|ネイティブ解像度の3Dビューをクリップボードへコピー|
|Ctrl+0|注視点を原点、回転を初期角度に戻し、現在のシーンに合わせてズームを調整|
|Ctrl+1〜6|各座標軸の正負方向から表示|
|矢印キー|カメラ回転|
|W/A/S/D|注視点を移動|
|Space / Shift+Space|注視点を+Z / -Zへ移動|
|`+` / `-`|ズーム|
|O|透視投影と正投影を切り替え|

下部パネルにはログとwgpu FPSを表示します。FPS上限は0〜120で調整でき、0は無制限です。描画解像度は20〜100%を5%刻みで設定でき、初期値は50%です。カメラ操作中は設定した解像度で描画し、動きが止まるとネイティブ解像度で再描画して表示を滑らかに切り替えます。視野角、正投影、グリッドと軸の表示もパネルから変更できます。

### メッシュ出力

メッシュはデュアルコンターリングで生成します。セルの一辺をmmで指定し、SDF面への再投影を行って頂点座標を調整します。出力処理はSTLではbinary STLへ逐次書き込み、OBJも一時ファイルを用いてメモリ使用量を抑えます。既定のセルサイズは0.3mmです。小さい値ほど細部を表現できますが、生成時間とファイルサイズが増えます。

GUIでは「書き出し…」または`Ctrl+Shift+E`でダイアログを開き、形式、セルサイズ、簡略化の許容誤差、保存先を指定します。既定は binary STL、セルサイズ 0.5 mm、許容誤差は初期セルサイズの 5%（0.025 mm）です。許容誤差を 0 にすると簡略化を無効にできます。保存先は直接入力するか「参照…」で選択します。

`Ctrl+E`は、シーンを開いてからの最初の書き出しではダイアログを開きます。書き出しに成功した後は、前回の形式・セルサイズ・許容誤差を使って同じファイルへ書き出します。

CLIでは出力先をカレントディレクトリの`scene.stl`、`scene.obj`または`scene.wgsl`にします。シーンファイルは`--scene`で指定できます。

```sh
cargo run --release -- --export stl 0.3 --scene examples/part.rhai
cargo run --release -- --export obj 0.3 --scene examples/part.rhai
cargo run --release -- --export wgsl --scene examples/part.rhai
```

形式を省略した`--export 0.3`はbinary STLとして出力します。セルサイズを省略した場合は0.3mmです。`--export wgsl`はシーン関数を描画シェーダーへ合成した、実行時と同じWGSLを出力します。メッシュは有限サイズのセルによる近似です。3Dプリント前にスライサーで閉曲面性や薄肉部を確認してください。

### キャプチャとシェーダー検証

CLIの`--capture`はGUIを起動せずにシーンをGPU描画し、PNGへ保存します。既定の出力名は`capture.png`、画像サイズは1280×720です。カメラはシーンが収まるように設定されます。シーンファイルは`--scene`で指定します。

```sh
cargo run --release -- --capture capture.png 1280 720 --scene examples/part.rhai
```

WESLから生成したWGSLをGPU上で検証するには次を実行します。

```sh
cargo run --release -- --validate-shader --scene examples/part.rhai
```

### フォント

Linuxではfontconfigのmonospace候補から先頭のフォントを最大3つ読み込みます。macOSとWindowsではシステムのフォントを検索します。日本語フォントがない環境ではパネルの日本語が表示できない場合があります。

### STEP

現在の出力形式はポリゴンメッシュのSTLとOBJです。STEPのような編集可能なB-rep形式への変換は行いません。SDFからSTEPを作るには境界面の抽出とCAD曲面への近似が別途必要になるため、現状はポリゴン出力を対象としています。
