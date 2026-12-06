intersection(1,[
    cylinder(70,20).translate([0,0,70/2]),

    smooth_union(10.0, [
        sphere(10).translate([0,0,45]),
        cube([15,15,15])
            .rotate([45,acos(sqrt(2.)/sqrt(3.))/PI()*180,0]).translate([0,0,20])
            .color(rgb("#6ca")).opacity(0.5),
        cylinder(4,15.).translate([0,0,2])
    ])
])
