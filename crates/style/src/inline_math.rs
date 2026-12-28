//! 标题里用 `$…$` 写的简单数学式，显示成普通文字：`$x_1^2$` 显示成 x₁²。
//!
//! 只在画布打开了这个开关时用，标题本身不改。上下标、分数、根号和常用符号认得，
//! 认不出来的整段原样显示。复杂的式子请用「方程」。

/// 画布上的开关：`{"on": true}`。
pub const INLINE_MATH: &str = "ramo.inlineMath";
/// 一段最多几个字节，太长的多半不是数学式。
const LONGEST: usize = 400;

/// 标题里没有能显示的数学式时返回 `None`。
pub fn render(text: &str) -> Option<String> {
    if !text.contains('$') {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut found = false;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        // `\$` 就是一个美元符号。
        if out.ends_with('\\') {
            out.pop();
            out.push('$');
            rest = &rest[at + 1..];
            found = true;
            continue;
        }
        let body = &rest[at + 1..];
        let end = body.find('$').filter(|e| *e <= LONGEST);
        // 「$5 到 $10」不是数学式：两边贴着空格或数字开头的价钱不算。
        let inner = end.map(|e| &body[..e]).filter(|s| {
            !s.is_empty()
                && !s.starts_with(char::is_whitespace)
                && !s.ends_with(char::is_whitespace)
                && !s.contains('\n')
        });
        match (inner.and_then(convert), end) {
            (Some(shown), Some(end)) => {
                out.push_str(&shown);
                rest = &body[end + 1..];
                found = true;
            }
            _ => {
                out.push('$');
                rest = body;
            }
        }
    }
    out.push_str(rest);
    found.then_some(out)
}

/// 正在读的一层。
struct Level {
    out: String,
    then: Then,
}

/// 这一层读完之后怎么用。
#[derive(Clone)]
enum Then {
    Plain,
    Raise,
    Lower,
    Root,
    /// 分子。
    Over,
    /// 分母，带着写好的分子。
    Under(String),
    /// `\text{…}`：里面的空格留着。
    Words,
}

fn convert(source: &str) -> Option<String> {
    let mut levels = vec![Level {
        out: String::new(),
        then: Then::Plain,
    }];
    // 下一个字符或一组花括号要交给谁。
    let mut waiting: Option<Then> = None;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        let words = matches!(levels.last()?.then, Then::Words);
        let piece: String = match c {
            '{' => {
                let then = waiting.take().unwrap_or(Then::Plain);
                levels.push(Level {
                    out: String::new(),
                    then,
                });
                if levels.len() > 16 {
                    return None;
                }
                continue;
            }
            '}' => {
                let done = levels.pop()?;
                if levels.is_empty() {
                    return None;
                }
                let shown = finish(done.then, done.out, &mut waiting)?;
                levels.last_mut()?.out.push_str(&shown);
                continue;
            }
            '^' | '_' if !words => {
                if waiting.is_some() {
                    return None;
                }
                waiting = Some(if c == '^' { Then::Raise } else { Then::Lower });
                continue;
            }
            '\\' => {
                let mut name = String::new();
                while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
                    name.push(c);
                }
                if name.is_empty() {
                    match chars.next()? {
                        ',' | ';' | ':' | ' ' => " ".into(),
                        '!' => continue,
                        c @ ('{' | '}' | '%' | '&' | '#' | '_' | '$') => c.into(),
                        _ => return None,
                    }
                } else {
                    let then = match name.as_str() {
                        "frac" | "dfrac" | "tfrac" => Some(Then::Over),
                        "sqrt" => Some(Then::Root),
                        "text" | "mathrm" | "mathbf" | "operatorname" => Some(Then::Words),
                        _ => None,
                    };
                    if then.is_some() {
                        if waiting.is_some() {
                            return None;
                        }
                        waiting = then;
                        continue;
                    }
                    symbol(&name)?.into()
                }
            }
            c if c.is_whitespace() && !words => continue,
            '-' if !words => "−".into(),
            c => c.into(),
        };
        let shown = match waiting.take() {
            Some(then) => finish(then, piece, &mut waiting)?,
            None => piece,
        };
        levels.last_mut()?.out.push_str(&shown);
    }
    let last = levels.pop()?;
    (levels.is_empty() && waiting.is_none() && !last.out.is_empty()).then_some(last.out)
}

/// 分子、分母和根号里不止一项时加括号，不然意思会变。
fn grouped(text: &str) -> String {
    let simple = text.chars().all(|c| c.is_alphanumeric() || c == '.')
        || (text.starts_with('(') && text.find(')') == Some(text.len() - 1));
    match simple {
        true => text.into(),
        false => format!("({text})"),
    }
}

fn finish(then: Then, text: String, waiting: &mut Option<Then>) -> Option<String> {
    Some(match then {
        Then::Plain | Then::Words => text,
        Then::Raise => shifted(&text, RAISED).unwrap_or_else(|| format!("^{}", grouped(&text))),
        Then::Lower => shifted(&text, LOWERED).unwrap_or_else(|| format!("_{}", grouped(&text))),
        Then::Root => format!("√{}", grouped(&text)),
        Then::Over => {
            *waiting = Some(Then::Under(text));
            String::new()
        }
        Then::Under(top) => format!("{}/{}", grouped(&top), grouped(&text)),
    })
}

const RAISED: &str =
    "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺−⁻=⁼(⁽)⁾nⁿiⁱaᵃbᵇcᶜdᵈeᵉfᶠgᵍhʰjʲkᵏlˡmᵐoᵒpᵖrʳsˢtᵗuᵘvᵛwʷxˣyʸzᶻ′′∘°TᵀNᴺ";
const LOWERED: &str = "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊−₋=₌(₍)₎aₐeₑhₕiᵢjⱼkₖlₗmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓ";

/// 逐字换成上标或下标；有一个字没有对应的就不换。
fn shifted(text: &str, pairs: &str) -> Option<String> {
    let one = |c: char| {
        let mut all = pairs.chars();
        while let (Some(from), Some(to)) = (all.next(), all.next()) {
            if from == c {
                return Some(to);
            }
        }
        None
    };
    text.chars().map(one).collect()
}

fn symbol(name: &str) -> Option<&'static str> {
    const NAMES: &[(&str, &str)] = &[
        ("alpha", "α"),
        ("beta", "β"),
        ("gamma", "γ"),
        ("delta", "δ"),
        ("epsilon", "ε"),
        ("varepsilon", "ε"),
        ("zeta", "ζ"),
        ("eta", "η"),
        ("theta", "θ"),
        ("iota", "ι"),
        ("kappa", "κ"),
        ("lambda", "λ"),
        ("mu", "μ"),
        ("nu", "ν"),
        ("xi", "ξ"),
        ("pi", "π"),
        ("rho", "ρ"),
        ("sigma", "σ"),
        ("tau", "τ"),
        ("upsilon", "υ"),
        ("phi", "φ"),
        ("varphi", "φ"),
        ("chi", "χ"),
        ("psi", "ψ"),
        ("omega", "ω"),
        ("Gamma", "Γ"),
        ("Delta", "Δ"),
        ("Theta", "Θ"),
        ("Lambda", "Λ"),
        ("Xi", "Ξ"),
        ("Pi", "Π"),
        ("Sigma", "Σ"),
        ("Phi", "Φ"),
        ("Psi", "Ψ"),
        ("Omega", "Ω"),
        ("times", "×"),
        ("cdot", "·"),
        ("div", "÷"),
        ("pm", "±"),
        ("mp", "∓"),
        ("ast", "∗"),
        ("le", "≤"),
        ("leq", "≤"),
        ("ge", "≥"),
        ("geq", "≥"),
        ("ne", "≠"),
        ("neq", "≠"),
        ("approx", "≈"),
        ("equiv", "≡"),
        ("sim", "∼"),
        ("propto", "∝"),
        ("ll", "≪"),
        ("gg", "≫"),
        ("infty", "∞"),
        ("partial", "∂"),
        ("nabla", "∇"),
        ("sum", "∑"),
        ("prod", "∏"),
        ("int", "∫"),
        ("oint", "∮"),
        ("in", "∈"),
        ("notin", "∉"),
        ("subset", "⊂"),
        ("subseteq", "⊆"),
        ("supset", "⊃"),
        ("cup", "∪"),
        ("cap", "∩"),
        ("emptyset", "∅"),
        ("forall", "∀"),
        ("exists", "∃"),
        ("neg", "¬"),
        ("land", "∧"),
        ("lor", "∨"),
        ("to", "→"),
        ("rightarrow", "→"),
        ("leftarrow", "←"),
        ("Rightarrow", "⇒"),
        ("Leftrightarrow", "⇔"),
        ("implies", "⇒"),
        ("iff", "⇔"),
        ("mapsto", "↦"),
        ("circ", "∘"),
        ("prime", "′"),
        ("angle", "∠"),
        ("perp", "⊥"),
        ("parallel", "∥"),
        ("triangle", "△"),
        ("ldots", "…"),
        ("cdots", "⋯"),
        ("dots", "…"),
        ("quad", " "),
        ("left", ""),
        ("right", ""),
        ("sin", "sin "),
        ("cos", "cos "),
        ("tan", "tan "),
        ("log", "log "),
        ("ln", "ln "),
        ("lim", "lim "),
        ("exp", "exp "),
        ("max", "max "),
        ("min", "min "),
    ];
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn simple_formulas_become_text_and_prices_stay() {
        let shown = |s: &str| render(s).unwrap_or_else(|| format!("原样：{s}"));
        assert_eq!(shown("$x_1^2 + y^{2}$ 等于"), "x₁²+y² 等于");
        assert_eq!(shown(r"能量 $E=mc^2$"), "能量 E=mc²");
        assert_eq!(shown(r"$\frac{a+b}{2}$"), "(a+b)/2");
        assert_eq!(shown(r"$\frac12$"), "1/2");
        assert_eq!(shown(r"$\sqrt{x}\le\pi$"), "√x≤π");
        assert_eq!(shown(r"$e^{-\alpha t}$"), "e^(−αt)");
        assert_eq!(shown(r"$90^\circ$"), "90°");
        assert_eq!(shown(r"$\text{速度 v}=1$"), "速度 v=1");
        for same in [
            "涨到 $5 又跌回 $3 了",
            "$",
            r"$\unknown{x}$",
            "$a}{b$",
            "$$",
            "没有",
        ] {
            assert_eq!(render(same), None, "{same}");
        }
    }
}
