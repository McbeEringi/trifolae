#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod camera;
mod capture;
mod cli;
mod editor;
mod egui_layer;
mod io;
mod mesh;
mod mesh_gpu;
mod platform;
mod rhai_scene;
mod scene;
mod shader;
mod wgpu_layer;
mod wgpu_util;

fn main() {
    cli::run();
}
