# SDFスクリプト リファレンス

- 距離・寸法の単位はmm
- 右手系 +Zが上
- SDFは表面で`0`, 内側で`-`, 外側で`+`

実装は主にRhaiで行い、必要に応じてRustに追加する。
まずmapを受け取る関数を実装し、そのラッパーを用意する。
可変引数では、可能なら軽量な実装を使う。

必要に応じて`Sdf2`は`.linear_extrude(1)`で`Sdf3`に暗黙変換される。

`no-volume`関数は中心線または輪郭までの符号なし距離を返す。正の`.offset(r)`で半径`r`の体積を与える。


## 型

| 型 | 説明 |
|---|---|
| `Uint` | 符号無し整数 |
| `Num` | 浮動小数点数 `float` . `int`からも暗黙に変換 |
| `Vec2` | 2Dベクトル `Num[2]` |
| `Vec3` | 3Dベクトル `Num[3]` |
| `Vec4` | 4Dベクトル `Num[4]` |
| `Mat2` | 2×2変換行列 `Num[4]` |
| `Mat3` | 3×3変換行列 `Num[9]` |
| `Mat4` | 4×4変換行列 `Num[16]` |
| `Sdf2` | XY平面上の2D形状 |
| `Sdf3` | 3D形状 |
| `Color` | 正規化RGBA色 `Vec4` 範囲外はclamp |
| `HexColor` | `#GG`(グレースケール), `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`形式の色 |
<!-- | `Bounds2` | 2D軸平行境界ボックス 実態は`#{origin<Vec2>,size<Vec2>}` | -->
<!-- | `Bounds3` | 3D軸平行境界ボックス 実態は`#{origin<Vec3>,size<Vec3>}` | -->

### swizzle
`VecN`の成分は`.x`や`.r`で取得できる。`.yx`や`.rgb`のように同じ系列から2〜4成分を指定すると配列を返す。

## 2Dプリミティブ

返値は全て`Sdf2`

### solid
| 関数 | 略記 | 説明 |
|---|---|---|
| `circle(#{r?<Num>=10, d?<Num>})` | `circle()` `circle(r)` | 円 |
| `pie(#{r?<Num>=10, d?<Num>, angle?<Num>=PI(), round?<Num>=0})` | `pie()` `pie(r)` `pie(r, angle)` `pie(r, angle, round)` | 角丸付き扇形 |
| `rect(#{size?<Num\|Vec2>=10, round?<Num\|Vec4>=0})` | `rect()` `rect(size)` `rect(size, round)` | 角丸付き矩形 |
| `polygon(#{points[]<Vec2>})` | `polygon(points)` | 任意のポリゴン |

`rect`の角丸は`Vec4`で左上、右上、右下、左下の順に指定する。角度の単位はラジアン。`pie`と`arc`の既定の開き角はπ (180度)。

`pie`の`round`は凸角の丸みの半径 (mm)。開き角がπより大きい場合は中心の凹角を残す。全円では形状は変わらない。全円を除き、上限は凸扇形では`r*sin(angle/2)/(1+sin(angle/2))`、開き角がπ以上では`r/2`。

### no-volume
| 関数 | 略記 | 説明 |
|---|---|---|
| `line(#{a?<Vec2>=[0,0], b?<Vec2>=[10,0], ra?<Num>=0, rb?<Num>=0})` | `line()` `line(b)` `line(a, b)` | 線分ab。ra、rbは両端の半径 |
| `arc(#{r?<Num>=10, angle?<Num>=PI()})` | `arc()` `arc(r)` `arc(r, angle)` | 円弧 |
<!-- | `quad(a<Vec2>, b<Vec2>, c<Vec2>)` | 二次ベジェ曲線 | -->
<!-- | `cubic(a<Vec2>, b<Vec2>, c<Vec2>, c<Vec2>)` | 三次ベジェ曲線 | -->

## 3Dプリミティブ

返値は全て`Sdf3`

### solid
| 関数 | 略記 | 説明 |
|---|---|---|
| `sphere(#{r?<Num>=10, d?<Num>})` | `sphere()` `sphere(r)` | 球 |
| `cube(#{size?<Num\|Vec3>=10, r?<Num>=0, rx?<Num\|Vec4>=r, ry?<Num\|Vec4>=r, rz?<Num\|Vec4>=r})` | `cube()` `cube(size)` `cube(size, r)` `cube(size, rx, ry, rz)` | 角丸付き直方体。軸別の値はその軸に平行な辺に適用 |
| `cylinder(#{r?<Num>=10, d?<Num> h?<Num>=10, round?<Num>=0})` | `cylinder()` `cylinder(r, h)` `cylinder(r, h, round)` `cylinder(r, h, round)` | 円柱 |
| `cone(#{r1?<Num>=10, r2?<Num>=0, d1?<Num>, d2<Num>, h?<Num>=10, round?<Num>=0})` | `cone()` `cone(r1, r2, h)` `cone(r1, r2, h, round)` | 円錐/円錐台|

### no-volume
| 関数 | 略記 | 説明 |
|---|---|---|
| `line(#{a?<Vec3>=[0,0,0], b?<Vec3>=[0,0,0], ra?<Num>=0, rb?<Num>=0})` | `line(b)` `line(a, b)` | 線分ab。ra、rbは両端の半径 |
| `torus(#{r?<Num>=10, d?<Num>, angle?<Num>=2*PI()})` | `torus()` `torus(r)` `torus(r, angle)` | XY平面上の円弧状の中心線。angleで弧の範囲を指定 |
| `torus_knot(#{r_maj?<Num>=10, d_maj?<Num>, r_min?<Num>=5, d_min?<Num>, p?<Uint>=2, q?<Uint>=3})` | `torus_knot()` `torus_knot([p,q])` `torus_knot(r_maj, [p,q])` `torus_knot(r_maj, r_min, [p,q])` | (p,q)型トーラス結び目 |
<!-- | `quad(a<Vec3>, b<Vec3>, c<Vec3>)` | 二次ベジェ曲線 | -->
<!-- | `cubic(a<Vec3>, b<Vec3>, c<Vec3>, c<Vec3>)` | 三次ベジェ曲線 | -->

端点を省略した`line()`や`line(#{ra: 1, rb: 2})`は`Sdf2`を返す。端点の一方を`Vec3`で指定した場合は`Sdf3`を返す。

`cube`の軸別角丸`rx`、`ry`、`rz`はそれぞれYZ、ZX、XY断面に対応する。`Vec4`の順は断面ごとに左上、右上、右下、左下。軸別指定は該当軸の`r`を上書きし、省略した軸には`r`を使う。複数軸の角丸が交わる部分では、各断面の共通部分を使う。

トーラス結び目の中心線は`((r_maj + r_min cos(qt)) cos(pt), (r_maj + r_min cos(qt)) sin(pt), r_min sin(qt))`です。`p`と`q`は1〜32の互いに素な整数です。断面の太さは`.offset(r)`で指定します。

## 形状メソッド

### Sdf 共通

| メソッド | 略記 | 説明 |
|---|---|---|
| `.offset(#{value?<Num>=0})` | `.offset()` `.offset(value)` | 表面を膨張・収縮 |
| `.shell(#{value?<Num>=0})` | `.shell()` `.shell(value)` | 指定厚の殻を作る |
| `.difference(#{shapes[]<SdfN>, smoothness?<Num>=CLOSURE_SMOOTHNESS})` | `- shapes[0]` `.difference()` `.difference(shapes)` `.difference(smoothness, shapes)` `.dif()` `.dif(shapes)` `.dif(smoothness, shapes)` | 形状を差し引く |

厚さ0の`.shell()`と`.shell(0)`は元の形状の符号なし距離を返す。

### Sdf2

| メソッド | 略記 | 説明 |
|---|---|---|
| `.mat(#{mat?<Mat2\|Mat3>=[1,0, 0,1]})` | `.mat()` `.mat(mat)` | 行列で座標を変換 |
| `.translate(#{pos?<Vec2>=[0,0]})` | `.tran ()で操作無しslate(pos)` `.move()` `.move(pos)` `.moveX()` `.moveX(pos[0])` `.moveY()` `.moveY(pos[1])` | 形状を移動 |
| `.rotate(#{value?<Num>=0})` | `.rotate()` `.rotate(value)` | Z軸回りに回転 (rad) |
| `.scale(#{value?<Num\|Vec2>=1})` | `.scale()` `.scale(value)` `.scaleX()` `.scaleX(value[0])` `.scaleY()` `.scaleY(value[1])` | 一様または軸別に拡大・縮小 |
| `.bend(#{value?<Vec2>=[0,0]})` | `.bend()` `.bend(value)` `.bendX()` `.bendX(value[0])` `.bendY()` `.bendY(value[1])` | 座標に応じて回転 |
| `.elongate(#{value?<Vec2>=[0,0]})` | `.elongate()` `.elongate(value)` `.elongateX()` `.elongateX(value[0])` `.elongateY()` `.elongateY(value[1])` | 符号を保って各軸に引き伸ばす |
| `.align(#{x?<Num\|()>=(), y?<Num\|()>=()})` | `.align()` `.align([x,y])` `.alignX(x)` `.alignY(y)` | 原点位置を寸法に対して-1~1で指定する ()で操作無し |
| `.linear_extrude(#{depth?<Num>=1})` | `.linear_extrude()` `.linear_extrude(depth)` | Z方向に直線押し出し |
| `.rotate_extrude(#{offset?<Num>=0})` | `.rotate_extrude()` `.rotate_extrude(offset)` | Xを半径、Yを高さとしてZ軸回りに回転 |
<!-- | `.domain(fn \|p:<VecN>\| -> p2<VecN>)` | 評価座標を変換 | -->
<!-- | `.displace(fn \|d:<Num>,p:<VecN>\| -> d2<Num>)` | 座標依存の値で表面を変位 | -->

`.mat()`は行優先（row-major）の行列を受け取る。行列と座標の列ベクトルの積で変換し、平行移動は最終列に置く。行配列または行優先の一次元配列で指定する。

`.bend([kx,ky])`は角度`kx*p.x + ky*p.y`でXY平面内を回転する。`Sdf3`では各成分が対応する平面内の回転量を表す。

`Sdf2`の押し出しメソッドは`Sdf3`を返す。

### Sdf3

| メソッド | 略記 | 説明 |
|---|---|---|
| `.mat(#{mat?<Mat3\|Mat4>=[1,0,0, 0,1,0, 0,0,1]})` | `.mat()` `.mat(mat)` | 行列で座標を変換 |
| `.translate(#{pos?<Vec3>=[0,0,0]})` | `.translate(pos)` `.move()` `.move(pos)` `.moveX()` `.moveX(pos[0])` `.moveY()` `.moveY(pos[1])` `.moveZ()` `.moveZ(pos[2])`| 形状を移動 |
| `.rotate(#{value?<Vec3>=[0,0,0]})` | `.rotate()` `.rotate(value)` `.rotateX()` `.rotateX(value[0])` `.rotateY()` `.rotateY(value[1])` `.rotateZ()` `.rotateZ(value[2])` | X,YZ軸回りに回転 (rad) |
| `.scale(#{value?<Num\|Vec3>=1})` | `.scale()` `.scale(value)` `.scaleX()` `.scaleX(value[0])` `.scaleY()` `.scaleY(value[1])` `.scaleZ()` `.scaleZ(value[2])` | 一様または軸別に拡大・縮小 |
| `.bend(#{value?<Vec3>=[0,0,0]})` | `.bend()` `.bend(value)` `.bendX()` `.bendX(value[0])` `.bendY()` `.bendY(value[1])` `.bendZ()` `.bendZ(value[2])` | 座標に応じて回転 |
| `.elongate(#{value?<Vec3>=[0,0,0]})` | `.elongate()` `.elongate(value)` `.elongateX()` `.elongateX(value[0])` `.elongateY()` `.elongateY(value[1])` `.elongateZ()` `.elongateZ(value[2])` | 符号を保って各軸に引き伸ばす |
| `.align(#{x?<Num\|()>=(), y?<Num\|()>=(), z?<Num\|()>=()})` | `.align()` `.align([x,y,z])` `.alignX(x)` `.alignY(y)` `.alignZ(z)` | 原点位置を寸法に対して-1~1で指定する ()で操作無し |


## マテリアルメソッド

`Sdf2` `Sdf3` に対して定義される

| メソッド | 略記 | 説明 |
|---|---|---|
| `.color(#{color?<Color\|HexColor>=DEFAULT_COLOR})` | `.color()` `.color(color)` | 色を設定 |
| `.opacity(#{value?<Num>=DEFAULT_OPACITY})` | `.opacity()` `.opacity(value)` `.alpha()` `.alpha(value)` | 0〜1の不透明度を設定 |
| `.refract(#{value?<Num>=1})` | `.refract()` `.refract(value)` | 透過光の屈折率を設定 (0より大きい値) |


アルファを含まない16進色と引数なしの`.color()`は既存の不透明度を保持する。RGBA配列とアルファを含む16進色は不透明度も設定する。

`.refract(1)`は光を直進させる。`.opacity(0.1)`などで透過する形状に屈折率を指定すると、プレビューで背後の形状が歪んで見える。

## 寸法参照

ゲッターとして実装

| プロパティ | 略記 | 説明 |
|---|---|---|
| `.size -> VecN` | `.width` `.height` `.depth` | 形状のAABB寸法を取得 |
## smoothness()

`smoothness(#{smoothness?<Num>=CLOSURE_SMOOTHNESS, shape<fn() -> SdfN>}) -> SdfN`
`smoothness(shape)` `smoothness(smoothness, shape)`
クロージャ内のCSGで使うsmoothnessの既定値を設定する。終了時に元の値へ戻り、入れ子にも対応する。

```rhai
smoothness(2.0, || {
    sphere(10) + cube(8).translate([8, 0, 0])
})
```

## 形状合成関数

入力が1形状なら、その形状をそのまま返す。

| 関数 | 略記 | 説明 |
|---|---|---|
| `union(#{shapes[]<SdfN>, smoothness?<Num>=CLOSURE_SMOOTHNESS})` | `shapes[0]+shapes[1]` `union(shapes)` `union(smoothness, shapes)` `uni(shapes)` `uni(smoothness, shapes)` | 形状を結合 |
| `intersection(#{shapes[]<SdfN>, smoothness?<Num>=CLOSURE_SMOOTHNESS})` | `shapes[0]*shapes[1]` `intersection(shapes)` `intersection(smoothness, shapes)` `int(shapes)` `int(smoothness, shapes)` | 形状の共通部分 |

## ヘルパー関数

| 関数 | 説明 |
|---|---|
| `deg2rad(degrees<Num\|Num[]>) -> Num\|Num[]` | 度数法を弧度法に変換 |
| `hex2rgba(color<HexColor>) -> Color` | 16進カラー文字列を正規化RGBAに変換 |
| `morph(a<SdfN>, b<SdfN>, x<Num>) -> SdfN` | sdf a,bの値をxで線形補完する xのclampは行わない |
<!-- | `aabb(shape<SdfN>) -> BoundsN` | 形状の境界ボックスを取得 | -->

## 参考資料

- [3D SDFs](https://iquilezles.org/articles/distfunctions/)
- [2D SDFs](https://iquilezles.org/articles/distfunctions2d/)
