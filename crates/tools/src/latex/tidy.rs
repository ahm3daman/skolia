//! Making the model's LaTeX, which has a space round every piece, look typed by a person.

/// Names with a command of their own, which the model spells out in `\operatorname`.
const NAMED: [&str; 28] = [
    "arccos", "arcsin", "arctan", "arg", "cos", "cosh", "cot", "coth", "csc", "deg", "det", "dim",
    "exp", "gcd", "hom", "inf", "ker", "lim", "ln", "log", "max", "min", "sec", "sin", "sinh",
    "sup", "tan", "tanh",
];

/// `latex` as its commands (`\frac`, `\,`) and single characters, spaces left out.
fn pieces(latex: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = latex;
    while let Some(first) = rest.chars().next() {
        let mut end = first.len_utf8();
        if first == '\\' {
            let name = rest[1..].find(|c: char| !c.is_ascii_alphabetic());
            end = match name {
                // One other character, as in `\,` or `\ `.
                Some(0) => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
                Some(letters) => 1 + letters,
                None => rest.len(),
            };
        }
        let (piece, after) = rest.split_at(end);
        if !first.is_whitespace() {
            out.push(piece);
        }
        rest = after;
    }
    out
}

/// Puts `latex` together with only the spaces it needs.
pub(super) fn tidy(latex: &str) -> String {
    let pieces = pieces(latex);
    let mut out = String::new();
    let mut i = 0;
    while i < pieces.len() {
        let mut piece = pieces[i].to_owned();
        i += 1;
        if piece == r"\operatorname" {
            let rest = &pieces[i..];
            let close = rest.iter().position(|&p| p == "}");
            let name = close
                .filter(|_| rest[0] == "{")
                .map(|end| rest[1..end].concat());
            if let Some(name) = name.filter(|name| NAMED.contains(&name.as_str())) {
                piece = format!("\\{name}");
                i += close.unwrap_or(0) + 1;
            }
        }
        let after_name = out
            .rfind('\\')
            .is_some_and(|at| at + 1 < out.len() && letters(&out[at + 1..]));
        // `\\ [` starts a row with a bracket; `\\[` would ask for a gap.
        let row = out.ends_with(r"\\") && piece == "[";
        if (after_name && piece.starts_with(|c: char| c.is_ascii_alphabetic())) || row {
            out.push(' ');
        }
        out.push_str(&piece);
    }
    out
}

fn letters(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn only_the_spaces_that_count_are_kept() {
        for (raw, want) in [
            (
                r"x = \frac { - b \pm \sqrt { b ^ { 2 } - 4 a c } } { 2 a }",
                r"x=\frac{-b\pm\sqrt{b^{2}-4ac}}{2a}",
            ),
            (r"i \hbar \partial t \, d x", r"i\hbar\partial t\,dx"),
            (r"\operatorname { c o s } \theta", r"\cos\theta"),
            (r"\operatorname { c o s } x", r"\cos x"),
            (r"\operatorname { T r } x", r"\operatorname{Tr}x"),
            (r"\operatorname* { l i m } x", r"\operatorname*{lim}x"),
            (r"a \\ [ b ] \\ c", r"a\\ [b]\\c"),
            (r"a \  b \{ c \}", r"a\ b\{c\}"),
            (
                r"\begin{matrix} {a} & {b} \end{matrix}",
                r"\begin{matrix}{a}&{b}\end{matrix}",
            ),
            // Words are spelt out too, and the spaces that count in them are `~`.
            (
                r"0 \mathrm { ~ f o r ~ a l l ~ } x",
                r"0\mathrm{~for~all~}x",
            ),
            // Cut off or odd, but no reason to fail.
            (r"\operatorname", r"\operatorname"),
            (r"\operatorname { c o s", r"\operatorname{cos"),
            (r"x \", r"x\"),
            ("é \\é α", "é\\éα"),
            ("", ""),
        ] {
            assert_eq!(tidy(raw), want, "{raw}");
        }
    }
}
