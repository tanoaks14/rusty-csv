//! Dynamic reference and local-binding formula functions: `LET`, `INDIRECT`, `OFFSET`.

use std::collections::HashMap;

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

pub(crate) const LET_PREFIX: &str = "__LET__";

/// Intercept `LET`, `INDIRECT`, `OFFSET`, and scoped `LET` variable lookups.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "LET" => Some(eval_let(args, resolver)),
        "INDIRECT" => Some(eval_indirect(args, resolver)),
        "OFFSET" => Some(eval_offset(args, resolver)),
        _ => None,
    }
}

pub(crate) struct LetResolver<'a> {
    pub(crate) parent: &'a dyn Resolver,
    pub(crate) vars: HashMap<String, Value>,
}

impl Resolver for LetResolver<'_> {
    fn resolve(&self, cell: &CellRef) -> Option<Value> {
        self.parent.resolve(cell)
    }

    fn now_serial(&self) -> Option<f64> {
        self.parent.now_serial()
    }
}

fn eval_let(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let scope = LetResolver {
        parent: resolver,
        vars: HashMap::new(),
    };
    eval_let_in(args, &scope)
}

fn eval_let_in(args: &[Expr], parent: &LetResolver<'_>) -> Value {
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return Value::Error(FormulaError::ValueError);
    }
    let mut scope = LetResolver {
        parent: parent.parent,
        vars: parent.vars.clone(),
    };
    let pair_count = (args.len() - 1) / 2;
    for i in 0..pair_count {
        let Expr::Call { name, args: empty } = &args[i * 2] else {
            return Value::Error(FormulaError::ValueError);
        };
        if !empty.is_empty() || !name.starts_with(LET_PREFIX) {
            return Value::Error(FormulaError::ValueError);
        }
        let val = eval_scoped(&args[i * 2 + 1], &scope);
        scope.vars.insert(name.clone(), val);
    }
    eval_scoped(&args[args.len() - 1], &scope)
}

pub(crate) fn eval_scoped(expr: &Expr, scope: &LetResolver<'_>) -> Value {
    match expr {
        Expr::Call { name, args } if args.is_empty() && name.starts_with(LET_PREFIX) => scope
            .vars
            .get(name)
            .cloned()
            .unwrap_or(Value::Error(FormulaError::NameError)),
        Expr::Call { name, args } if name == "LET" => eval_let_in(args, scope),
        Expr::Negate(inner) => {
            let v = eval_scoped(inner, scope);
            let tmp = Expr::Negate(Box::new(val_to_expr(&v)));
            eval_with(&tmp, scope)
        }
        Expr::Binary { op, lhs, rhs } => {
            let lv = eval_scoped(lhs, scope);
            let rv = eval_scoped(rhs, scope);
            let tmp = Expr::Binary {
                op: op.clone(),
                lhs: Box::new(val_to_expr(&lv)),
                rhs: Box::new(val_to_expr(&rv)),
            };
            eval_with(&tmp, scope)
        }
        Expr::Compare { op, lhs, rhs } => {
            let lv = eval_scoped(lhs, scope);
            let rv = eval_scoped(rhs, scope);
            let tmp = Expr::Compare {
                op: op.clone(),
                lhs: Box::new(val_to_expr(&lv)),
                rhs: Box::new(val_to_expr(&rv)),
            };
            eval_with(&tmp, scope)
        }
        Expr::Call { name, args } => {
            let mapped: Vec<Expr> = args.iter().map(|a| subst_vars(a, scope)).collect();
            eval_with(
                &Expr::Call {
                    name: name.clone(),
                    args: mapped,
                },
                scope,
            )
        }
        other => eval_with(other, scope),
    }
}

fn subst_vars(expr: &Expr, scope: &LetResolver<'_>) -> Expr {
    match expr {
        Expr::Call { name, args } if args.is_empty() && name.starts_with(LET_PREFIX) => scope
            .vars
            .get(name)
            .map_or_else(|| expr.clone(), val_to_expr),
        Expr::Negate(inner) => Expr::Negate(Box::new(subst_vars(inner, scope))),
        Expr::Binary { op, lhs, rhs } => Expr::Binary {
            op: op.clone(),
            lhs: Box::new(subst_vars(lhs, scope)),
            rhs: Box::new(subst_vars(rhs, scope)),
        },
        Expr::Compare { op, lhs, rhs } => Expr::Compare {
            op: op.clone(),
            lhs: Box::new(subst_vars(lhs, scope)),
            rhs: Box::new(subst_vars(rhs, scope)),
        },
        Expr::Call { name, args } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| subst_vars(a, scope)).collect(),
        },
        other => other.clone(),
    }
}

fn val_to_expr(val: &Value) -> Expr {
    match val {
        Value::Number(n) => Expr::Number(*n),
        Value::Bool(b) => Expr::Bool(*b),
        Value::Text(s) => Expr::Text(s.clone()),
        Value::Date(d) => Expr::Number(*d),
        _ => Expr::Text(String::new()),
    }
}

fn eval_indirect(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [ref_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let text = match eval_with(ref_expr, resolver) {
        Value::Text(s) => s.replace('$', ""),
        Value::Error(e) => return Value::Error(e),
        _ => return Value::Error(FormulaError::RefError),
    };
    if let Some((a, b)) = text.split_once(':') {
        let (Some(start), Some(end)) = (CellRef::parse(a.trim()), CellRef::parse(b.trim())) else {
            return Value::Error(FormulaError::RefError);
        };
        if start.column != end.column {
            return Value::Error(FormulaError::RefError);
        }
        let lo = start.row.min(end.row);
        let hi = start.row.max(end.row);
        let mut items = Vec::new();
        for r in lo..=hi {
            let cell = CellRef {
                column: start.column.clone(),
                row: r,
            };
            if let Some(v) = resolver.resolve(&cell) {
                items.push(v);
            }
        }
        return Value::Array(items);
    }
    CellRef::parse(text.trim())
        .and_then(|c| resolver.resolve(&c))
        .unwrap_or(Value::Error(FormulaError::RefError))
}

fn eval_offset(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 3 || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let Expr::Cell(base) = &args[0] else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(dr), Some(dc)) = (
        eval_isize(&args[1], resolver),
        eval_isize(&args[2], resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(base_col) = col_to_index(&base.column).and_then(|c| isize::try_from(c).ok()) else {
        return Value::Error(FormulaError::RefError);
    };
    let Ok(base_row) = isize::try_from(base.row) else {
        return Value::Error(FormulaError::RefError);
    };
    let (new_col, new_row) = (base_col + dc, base_row + dr);
    if new_col < 0 || new_row < 1 {
        return Value::Error(FormulaError::RefError);
    }
    let (Ok(col_u), Ok(row_u)) = (usize::try_from(new_col), u32::try_from(new_row)) else {
        return Value::Error(FormulaError::RefError);
    };
    let col_name = index_to_col(col_u);
    if let Some(h_expr) = args.get(3) {
        let Some(h) = eval_isize(h_expr, resolver).filter(|&n| n >= 1) else {
            return Value::Error(FormulaError::ValueError);
        };
        let hu = u32::try_from(h).unwrap_or(1);
        let mut items = Vec::new();
        for i in 0..hu {
            let cell = CellRef {
                column: col_name.clone(),
                row: row_u + i,
            };
            if let Some(v) = resolver.resolve(&cell) {
                items.push(v);
            }
        }
        return Value::Array(items);
    }
    resolver
        .resolve(&CellRef {
            column: col_name,
            row: row_u,
        })
        .unwrap_or(Value::Error(FormulaError::RefError))
}

fn eval_isize(expr: &Expr, resolver: &dyn Resolver) -> Option<isize> {
    match eval_with(expr, resolver) {
        Value::Number(n) if n.is_finite() => format!("{:.0}", n.trunc()).parse::<isize>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_formula;

    #[test]
    fn evaluates_let_indirect_and_offset() -> AppResult<()> {
        let mut s = Sheet::new(vec!["a".into(), "b".into()], vec![]);
        s.set_input("A1", "10")?;
        s.set_input("A2", "20")?;
        s.set_input("A3", "30")?;
        s.set_input("B1", "5")?;
        assert_eq!(
            eval_sheet_formula(&s, "=LET(x, 10, y, x * 2, x + y)")?,
            Value::Number(30.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=LET(x, A1, SUM(x, B1, x))")?,
            Value::Number(25.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=INDIRECT(\"A\" & 2)")?,
            Value::Number(20.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=SUM(INDIRECT(\"A1:A3\"))")?,
            Value::Number(60.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=OFFSET(A1, 2, 0)")?,
            Value::Number(30.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=SUM(OFFSET(A1, 0, 0, 3))")?,
            Value::Number(60.0)
        );
        Ok(())
    }
}
