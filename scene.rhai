let blue_sphere = sphere(50.0)
    .translate([0.0, 0.0, 100.0])
    .opacity(0.2);
let sphere2 = sphere(50.0)
    .translate([100.0, 0.0, 0.0])
    .color(0.20, 0.62, 0.98);
    // .opacity(0.1);
let orange_box = cube([100.0, 100.0, 100.0])
    .color(0.96, 0.38, 0.16)
    .opacity(0.8);

smooth_union(10.0, [
    blue_sphere,
    orange_box.rotate([0,0,45]),
    sphere2,
    cylinder(50.,10.).translate([-100.,0,0])
])
