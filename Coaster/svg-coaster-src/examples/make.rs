//! cargo run --example make -- in.svg out.json [size] [thickness] [layer]
use svg_coaster::{design, shapes};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = |i: usize, d: f64| a.get(i).map(|s| s.parse().unwrap()).unwrap_or(d);
    let mut d = shapes::read(&std::fs::read(&a[1]).unwrap()).unwrap(); let backing = a.get(6).map(|s| s.as_str()).unwrap_or("outline"); let size = f(3, 90.0); let margin = f(7, 3.0); let backing = match backing { "circle" => { d.fit_radius(size / 2.0 - margin); design::Backing::Circle(size) } "square" => { d.fit_longest(size - 2.0 * margin); design::Backing::Square(size, size * 0.1) } _ => { d.fit_longest(size); design::Backing::Outline } };
    let b = design::build(&d.shapes, &design::Options { name: "coaster".into(), backing, thickness: f(4, 4.0), colour_layer: f(5, 1.0), base_colour: None });
    std::fs::write(&a[2], serde_json::to_string(&b.doc).unwrap()).unwrap();
    eprintln!("{} shapes, {} covered, base {}, bodies {:?}, notes {:?}", d.shapes.len(), b.covered, design::hex(b.base_colour),
        b.bodies.iter().map(|x| format!("{} {}", x.0, design::hex(x.1))).collect::<Vec<_>>(), d.notes);
}
