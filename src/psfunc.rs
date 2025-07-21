//! Type 4 functions: a small PostScript subset (no loops, no names), ISO 32000 7.10.5.

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Num(f64),
    Bool(bool),
    Word(Word),
    If(Vec<Op>),
    IfElse(Vec<Op>, Vec<Op>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Word {
    Abs,
    Add,
    Atan,
    Ceiling,
    Cos,
    Cvi,
    Cvr,
    Div,
    Exp,
    Floor,
    Idiv,
    Ln,
    Log,
    Mod,
    Mul,
    Neg,
    Round,
    Sin,
    Sqrt,
    Sub,
    Truncate,
    And,
    Bitshift,
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
    Not,
    Or,
    Xor,
    Copy,
    Dup,
    Exch,
    Index,
    Pop,
    Roll,
}

fn word(w: &str) -> Option<Word> {
    use Word::*;
    Some(match w {
        "abs" => Abs,
        "add" => Add,
        "atan" => Atan,
        "ceiling" => Ceiling,
        "cos" => Cos,
        "cvi" => Cvi,
        "cvr" => Cvr,
        "div" => Div,
        "exp" => Exp,
        "floor" => Floor,
        "idiv" => Idiv,
        "ln" => Ln,
        "log" => Log,
        "mod" => Mod,
        "mul" => Mul,
        "neg" => Neg,
        "round" => Round,
        "sin" => Sin,
        "sqrt" => Sqrt,
        "sub" => Sub,
        "truncate" => Truncate,
        "and" => And,
        "bitshift" => Bitshift,
        "eq" => Eq,
        "ge" => Ge,
        "gt" => Gt,
        "le" => Le,
        "lt" => Lt,
        "ne" => Ne,
        "not" => Not,
        "or" => Or,
        "xor" => Xor,
        "copy" => Copy,
        "dup" => Dup,
        "exch" => Exch,
        "index" => Index,
        "pop" => Pop,
        "roll" => Roll,
        _ => return None,
    })
}

fn tokenize(src: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in src.char_indices() {
        if c == '{' || c == '}' || c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push(&src[s..i]);
            }
            if c != ' ' && !c.is_whitespace() {
                out.push(&src[i..i + 1]);
            }
        } else if c == '%' {
            break;
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push(&src[s..]);
    }
    out
}

/// parse the outermost `{ ... }`
pub fn parse(src: &[u8]) -> Option<Vec<Op>> {
    // strip comments line by line first
    let text: String =
        String::from_utf8_lossy(src).lines().map(|l| l.split('%').next().unwrap_or("")).collect::<Vec<_>>().join(" ");
    let toks = tokenize(&text);
    let mut pos = toks.iter().position(|t| *t == "{")? + 1;
    let prog = block(&toks, &mut pos, 0)?;
    Some(prog)
}

fn block(toks: &[&str], pos: &mut usize, depth: usize) -> Option<Vec<Op>> {
    if depth > 32 {
        return None;
    }
    let mut ops = vec![];
    // finished sub-blocks waiting for their if/ifelse
    let mut pending: Vec<Vec<Op>> = vec![];
    while *pos < toks.len() {
        let t = toks[*pos];
        *pos += 1;
        match t {
            "}" => return Some(ops),
            "{" => pending.push(block(toks, pos, depth + 1)?),
            "if" => ops.push(Op::If(pending.pop()?)),
            "ifelse" => {
                let b = pending.pop()?;
                let a = pending.pop()?;
                ops.push(Op::IfElse(a, b));
            }
            "true" => ops.push(Op::Bool(true)),
            "false" => ops.push(Op::Bool(false)),
            t => match t.parse::<f64>() {
                Ok(n) => ops.push(Op::Num(n)),
                Err(_) => ops.push(Op::Word(word(t)?)),
            },
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum V {
    N(f64),
    B(bool),
}

impl V {
    fn n(self) -> f64 {
        match self {
            V::N(n) => n,
            V::B(b) => b as i32 as f64,
        }
    }
    fn i(self) -> i64 {
        self.n() as i64
    }
}

const MAX_STACK: usize = 100;

pub fn run(prog: &[Op], input: &[f64]) -> Option<Vec<f64>> {
    let mut st: Vec<V> = input.iter().map(|&x| V::N(x)).collect();
    exec(prog, &mut st, 0)?;
    Some(st.into_iter().map(V::n).collect())
}

fn exec(prog: &[Op], st: &mut Vec<V>, depth: usize) -> Option<()> {
    use Word::*;
    if depth > 32 {
        return None;
    }
    for op in prog {
        if st.len() > MAX_STACK {
            return None;
        }
        match op {
            Op::Num(n) => st.push(V::N(*n)),
            Op::Bool(b) => st.push(V::B(*b)),
            Op::If(a) => {
                if let V::B(true) = st.pop()? {
                    exec(a, st, depth + 1)?;
                }
            }
            Op::IfElse(a, b) => match st.pop()? {
                V::B(true) => exec(a, st, depth + 1)?,
                _ => exec(b, st, depth + 1)?,
            },
            Op::Word(w) => {
                let un = |st: &mut Vec<V>, f: fn(f64) -> f64| -> Option<()> {
                    let a = st.pop()?.n();
                    st.push(V::N(f(a)));
                    Some(())
                };
                let bin = |st: &mut Vec<V>, f: fn(f64, f64) -> f64| -> Option<()> {
                    let b = st.pop()?.n();
                    let a = st.pop()?.n();
                    st.push(V::N(f(a, b)));
                    Some(())
                };
                let cmp = |st: &mut Vec<V>, f: fn(f64, f64) -> bool| -> Option<()> {
                    let b = st.pop()?.n();
                    let a = st.pop()?.n();
                    st.push(V::B(f(a, b)));
                    Some(())
                };
                match w {
                    Abs => un(st, f64::abs)?,
                    Neg => un(st, |a| -a)?,
                    Ceiling => un(st, f64::ceil)?,
                    Floor => un(st, f64::floor)?,
                    Round => un(st, |a| (a + 0.5).floor())?,
                    Truncate | Cvi => un(st, f64::trunc)?,
                    Cvr => {}
                    Sqrt => un(st, |a| a.max(0.0).sqrt())?,
                    Sin => un(st, |a| a.to_radians().sin())?,
                    Cos => un(st, |a| a.to_radians().cos())?,
                    Ln => un(st, |a| a.ln())?,
                    Log => un(st, |a| a.log10())?,
                    Add => bin(st, |a, b| a + b)?,
                    Sub => bin(st, |a, b| a - b)?,
                    Mul => bin(st, |a, b| a * b)?,
                    Div => bin(st, |a, b| if b == 0.0 { 0.0 } else { a / b })?,
                    Idiv => bin(st, |a, b| if b as i64 == 0 { 0.0 } else { (a as i64 / b as i64) as f64 })?,
                    Mod => bin(st, |a, b| if b as i64 == 0 { 0.0 } else { (a as i64 % b as i64) as f64 })?,
                    Exp => bin(st, f64::powf)?,
                    Atan => bin(st, |a, b| {
                        let d = a.atan2(b).to_degrees();
                        if d < 0.0 { d + 360.0 } else { d }
                    })?,
                    Eq => cmp(st, |a, b| a == b)?,
                    Ne => cmp(st, |a, b| a != b)?,
                    Gt => cmp(st, |a, b| a > b)?,
                    Ge => cmp(st, |a, b| a >= b)?,
                    Lt => cmp(st, |a, b| a < b)?,
                    Le => cmp(st, |a, b| a <= b)?,
                    And | Or | Xor => {
                        let (b, a) = (st.pop()?, st.pop()?);
                        st.push(match (a, b) {
                            (V::B(a), V::B(b)) => V::B(match w {
                                And => a & b,
                                Or => a | b,
                                _ => a ^ b,
                            }),
                            (a, b) => V::N(match w {
                                And => a.i() & b.i(),
                                Or => a.i() | b.i(),
                                _ => a.i() ^ b.i(),
                            } as f64),
                        });
                    }
                    Not => match st.pop()? {
                        V::B(b) => st.push(V::B(!b)),
                        V::N(n) => st.push(V::N(!(n as i64) as f64)),
                    },
                    Bitshift => {
                        let s = st.pop()?.i().clamp(-63, 63);
                        let a = st.pop()?.i();
                        st.push(V::N(if s >= 0 { a << s } else { a >> -s } as f64));
                    }
                    Dup => {
                        let a = *st.last()?;
                        st.push(a);
                    }
                    Pop => {
                        st.pop()?;
                    }
                    Exch => {
                        let n = st.len();
                        if n < 2 {
                            return None;
                        }
                        st.swap(n - 1, n - 2);
                    }
                    Copy => {
                        let k = st.pop()?.i();
                        if k < 0 || k as usize > st.len() {
                            return None;
                        }
                        let start = st.len() - k as usize;
                        st.extend_from_within(start..);
                    }
                    Index => {
                        let k = st.pop()?.i();
                        if k < 0 || k as usize >= st.len() {
                            return None;
                        }
                        let v = st[st.len() - 1 - k as usize];
                        st.push(v);
                    }
                    Roll => {
                        let j = st.pop()?.i();
                        let n = st.pop()?.i();
                        if n < 0 || n as usize > st.len() {
                            return None;
                        }
                        if n > 0 {
                            let len = st.len();
                            let s = &mut st[len - n as usize..];
                            s.rotate_right(j.rem_euclid(n) as usize);
                        }
                    }
                }
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(src: &str, input: &[f64]) -> Vec<f64> {
        run(&parse(src.as_bytes()).expect("parse"), input).expect("run")
    }

    #[test]
    fn arithmetic() {
        assert_eq!(eval("{ 2 mul 1 add }", &[3.0]), [7.0]);
        assert_eq!(eval("{ 7 2 idiv 7 2 mod }", &[]), [3.0, 1.0]);
        assert_eq!(eval("{ 2 sqrt dup mul round }", &[]), [2.0]);
        assert_eq!(eval("{ 90 sin 0 cos add }", &[]), [2.0]);
        assert_eq!(eval("{ 1 1 atan }", &[]), [45.0]);
        // no division by zero panics
        assert_eq!(eval("{ 1 0 div }", &[]), [0.0]);
    }

    #[test]
    fn stack_ops() {
        assert_eq!(eval("{ exch }", &[1.0, 2.0]), [2.0, 1.0]);
        assert_eq!(eval("{ 2 copy }", &[1.0, 2.0]), [1.0, 2.0, 1.0, 2.0]);
        assert_eq!(eval("{ 1 index }", &[1.0, 2.0]), [1.0, 2.0, 1.0]);
        assert_eq!(eval("{ 3 1 roll }", &[1.0, 2.0, 3.0]), [3.0, 1.0, 2.0]);
        assert_eq!(eval("{ 3 -1 roll }", &[1.0, 2.0, 3.0]), [2.0, 3.0, 1.0]);
        assert_eq!(eval("{ pop }", &[1.0, 2.0]), [1.0]);
    }

    #[test]
    fn conditionals() {
        let prog = "{ dup 0.5 gt { pop 1 } { 2 mul } ifelse }";
        assert_eq!(eval(prog, &[0.75]), [1.0]);
        assert_eq!(eval(prog, &[0.25]), [0.5]);
        assert_eq!(eval("{ dup 0 eq { pop 9 } if }", &[0.0]), [9.0]);
        assert_eq!(eval("{ true false or not }", &[]), [0.0]);
        assert_eq!(eval("{ 1 4 bitshift 12 3 and }", &[]), [16.0, 0.0]);
    }

    #[test]
    fn spot_colour_tint_transform() {
        // the shape Illustrator writes for a CMYK spot: tint -> c m y k
        let prog = "{dup 0 mul exch dup 0.5 mul exch dup 1 mul exch 0 mul}";
        assert_eq!(eval(prog, &[1.0]), [0.0, 0.5, 1.0, 0.0]);
        assert_eq!(eval(prog, &[0.5]), [0.0, 0.25, 0.5, 0.0]);
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(parse(b"{ 1 2 frobnicate }").is_none());
        assert!(parse(b"{ 1 2 add").is_none());
        assert!(parse(b"1 2 add").is_none());
        assert!(run(&parse(b"{ add }").unwrap(), &[]).is_none());
        assert!(run(&parse(b"{ 5 index }").unwrap(), &[1.0]).is_none());
        // stack bomb
        let bomb = format!("{{ {} }}", "dup ".repeat(500));
        assert!(run(&parse(bomb.as_bytes()).unwrap(), &[1.0]).is_none());
    }
}
