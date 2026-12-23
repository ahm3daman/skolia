//! S5 spike: can RaTeX typeset the formulas of a physics or maths paper offline, fast enough,
//! and refuse bad input without crashing? Writes PNGs to the folder given.
//! Throwaway code. See docs/spikes/s5-latex.md.

use std::time::Instant;

use ratex_layout::{layout, to_display_list, LayoutOptions};
use ratex_render::{render_to_png, RenderOptions};
use ratex_types::color::Color;

const GOOD: &[&str] = &[
    r"E = mc^2",
    r"\rho_{AB} = \mathrm{Tr}_\phi \left[ U |0\rangle\langle 0| U^\dagger \right]",
    r"\mathcal{N} > 0 \iff |X| > \sqrt{P_A P_B}",
    r"\int_{-\infty}^{\infty} e^{-x^2/2}\,dx = \sqrt{2\pi}",
    r"\sum_{n=0}^{\infty} \frac{(-1)^n x^{2n}}{(2n)!} = \cos x",
    r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}^{-1}",
    r"\begin{aligned} \nabla \cdot \mathbf{E} &= \rho/\epsilon_0 \\ \nabla \times \mathbf{B} &= \mu_0 \mathbf{J} \end{aligned}",
    r"f(x) = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}",
    r"G_{\mu\nu} + \Lambda g_{\mu\nu} = \frac{8\pi G}{c^4} T_{\mu\nu}",
    r"\hat{H}\lvert\psi\rangle = i\hbar \frac{\partial}{\partial t}\lvert\psi\rangle",
    r"\lim_{N\to\infty} \prod_{k=1}^{N} \left(1 + \frac{z}{k}\right) e^{-z/k}",
    r"\mathbb{R}^n \ni x \mapsto \operatorname{arg\,min}_y \|x-y\|_2",
    r"\newcommand{\ket}[1]{|#1\rangle} \ket{\Psi} \otimes \ket{\Phi}",
];

fn bad() -> Vec<(&'static str, String)> {
    vec![
        ("unclosed group", r"\frac{a}{".into()),
        ("unknown command", r"\nosuchthing{x}".into()),
        ("empty", String::new()),
        (
            "deep nesting",
            format!("{}x{}", "{".repeat(100_000), "}".repeat(100_000)),
        ),
        (
            "nested fractions",
            format!("{}x{}", r"\frac{".repeat(5_000), "}{y}".repeat(5_000)),
        ),
        ("macro loop", r"\def\a{\a\a}\a".into()),
        ("very long", "x+".repeat(200_000)),
    ]
}

fn render(source: &str, color: Color) -> Result<Vec<u8>, String> {
    let nodes = ratex_parser::parse(source).map_err(|e| e.to_string())?;
    let options = LayoutOptions {
        color,
        ..LayoutOptions::default()
    };
    let list = to_display_list(&layout(&nodes, &options));
    let render = RenderOptions {
        background_color: Color::new(0.0, 0.0, 0.0, 0.0),
        device_pixel_ratio: 1.0,
        font_size: 32.0,
        ..RenderOptions::default()
    };
    render_to_png(&list, &render)
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "out".into());
    std::fs::create_dir_all(&out).expect("output folder");
    for (i, source) in GOOD.iter().enumerate() {
        let start = Instant::now();
        match render(source, Color::BLACK) {
            Ok(png) => {
                println!("good {i}: {:?}, {} bytes", start.elapsed(), png.len());
                std::fs::write(format!("{out}/{i:02}.png"), png).expect("write");
            }
            Err(e) => println!("good {i}: FAILED {e}"),
        }
    }
    // All on one sheet, to look at; in a light colour on nothing, as a dark theme would want.
    let sheet = format!(
        r"\begin{{gathered}} {} \end{{gathered}}",
        GOOD[..12].join(r" \\ ")
    );
    match render(&sheet, Color::BLACK) {
        Ok(png) => std::fs::write(format!("{out}/sheet.png"), png).expect("write"),
        Err(e) => println!("sheet: FAILED {e}"),
    }
    for (name, source) in bad() {
        println!("{name}: trying");
        let start = Instant::now();
        let result = render(&source, Color::BLACK);
        let said = match result {
            Ok(png) => format!("rendered {} bytes", png.len()),
            Err(e) => format!("error: {}", e.chars().take(100).collect::<String>()),
        };
        println!("{name}: {:?}, {said}", start.elapsed());
    }
}
