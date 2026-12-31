//! Exhaustive integration matrix covering all 169 built-in Excel functions,
//! nested combinations, error propagation, dynamic arrays, and cross-sheet refs.

use rusty_csv::domain::formula::{FormulaError, Value};
use rusty_csv::domain::sheet::Sheet;
use rusty_csv::domain::workbook::Workbook;
use rusty_csv::error::AppResult;
use rusty_csv::formula::{FUNCTION_NAMES, eval_sheet_formula, eval_workbook_formula, evaluate};

fn sample_sheet() -> AppResult<Sheet> {
    let mut s = Sheet::new(
        vec!["cat".to_owned(), "qty".to_owned(), "price".to_owned()],
        vec![],
    );
    let rows = [
        ("North", "10", "5"),
        ("South", "20", "10"),
        ("North", "30", "15"),
        ("East", "20", "20"),
    ];
    for (i, (c, q, p)) in rows.iter().enumerate() {
        let r = i + 1;
        s.set_input(&format!("A{r}"), c)?;
        s.set_input(&format!("B{r}"), q)?;
        s.set_input(&format!("C{r}"), p)?;
    }
    Ok(s)
}

const SAMPLES: &[(&str, &str)] = &[
    ("ABS", "=ABS(-5)"),
    ("ACOS", "=ACOS(0.5)"),
    ("AGGREGATE", "=AGGREGATE(9,6,B1:B4)"),
    ("AND", "=AND(TRUE,1=1)"),
    ("ASIN", "=ASIN(0.5)"),
    ("ATAN", "=ATAN(1)"),
    ("ATAN2", "=ATAN2(1,1)"),
    ("AVEDEV", "=AVEDEV(1,2,3)"),
    ("AVERAGE", "=AVERAGE(B1:B4)"),
    ("AVERAGEA", "=AVERAGEA(1,TRUE,\"x\")"),
    ("AVERAGEIF", "=AVERAGEIF(A1:A4,\"North\",B1:B4)"),
    ("BASE", "=BASE(15,16,4)"),
    ("BITAND", "=BITAND(6,3)"),
    ("BITOR", "=BITOR(6,3)"),
    ("BITXOR", "=BITXOR(6,3)"),
    ("BYROW", "=SUM(BYROW(B1:B4,LAMBDA(x,x+1)))"),
    ("CEILING", "=CEILING(2.3,0.5)"),
    ("CEILING.MATH", "=CEILING.MATH(2.3,1)"),
    ("CHAR", "=CHAR(65)"),
    ("CHOOSE", "=CHOOSE(2,\"a\",\"b\")"),
    ("CLEAN", "=CLEAN(\"hi\")"),
    ("CODE", "=CODE(\"A\")"),
    ("COMBIN", "=COMBIN(5,2)"),
    ("CONCAT", "=CONCAT(\"a\",\"b\")"),
    ("COS", "=COS(0)"),
    ("COSH", "=COSH(0)"),
    ("COUNT", "=COUNT(B1:B4)"),
    ("COUNTA", "=COUNTA(A1:A4)"),
    ("COUNTBLANK", "=COUNTBLANK(\"\")"),
    ("COUNTIF", "=COUNTIF(A1:A4,\"North\")"),
    ("COUNTIFS", "=COUNTIFS(A1:A4,\"North\",B1:B4,\">15\")"),
    ("DATE", "=DATE(2026,1,5)"),
    ("DATEDIF", "=DATEDIF(DATE(2026,1,1),DATE(2026,1,11),\"D\")"),
    ("DAY", "=DAY(DATE(2026,1,5))"),
    ("DAYS", "=DAYS(DATE(2026,1,10),DATE(2026,1,1))"),
    ("DDB", "=DDB(1000,100,5,1)"),
    ("DEGREES", "=DEGREES(PI())"),
    ("DEVSQ", "=DEVSQ(1,2,3)"),
    ("DOLLAR", "=DOLLAR(12.5,2)"),
    ("EDATE", "=EDATE(DATE(2026,1,15),2)"),
    ("EFFECT", "=EFFECT(0.1,4)"),
    ("EOMONTH", "=EOMONTH(DATE(2026,1,5),0)"),
    ("EVEN", "=EVEN(1.5)"),
    ("EXACT", "=EXACT(\"Ab\",\"Ab\")"),
    ("EXP", "=EXP(0)"),
    ("FACT", "=FACT(5)"),
    ("FILTER", "=COUNT(FILTER(B1:B4,B1:B4>15))"),
    ("FIND", "=FIND(\"b\",\"abc\")"),
    ("FIXED", "=FIXED(12.345,2)"),
    ("FLOOR", "=FLOOR(2.9,1)"),
    ("FV", "=FV(0.1,1,-100)"),
    ("GCD", "=GCD(12,18)"),
    ("GEOMEAN", "=GEOMEAN(4,16)"),
    ("HARMEAN", "=HARMEAN(2,2)"),
    ("HOUR", "=HOUR(0.5)"),
    ("IF", "=IF(1<2,10,20)"),
    ("IFERROR", "=IFERROR(1/0,99)"),
    ("IFNA", "=IFNA(MATCH(\"nope\",A1:A4,0),42)"),
    ("IFS", "=IFS(1=2,1,2=2,2)"),
    ("INDEX", "=INDEX(B1:B4,2)"),
    ("INDIRECT", "=INDIRECT(\"B\" & 2)"),
    ("INT", "=INT(3.9)"),
    ("IRR", "=IRR(-100,60,60)"),
    ("ISBLANK", "=ISBLANK(\"\")"),
    ("ISERROR", "=ISERROR(1/0)"),
    ("ISEVEN", "=ISEVEN(4)"),
    ("ISLOGICAL", "=ISLOGICAL(TRUE)"),
    ("ISNA", "=ISNA(MATCH(\"nope\",A1:A4,0))"),
    ("ISNUMBER", "=ISNUMBER(42)"),
    ("ISODD", "=ISODD(5)"),
    ("ISOWEEKNUM", "=ISOWEEKNUM(DATE(2026,1,5))"),
    ("ISTEXT", "=ISTEXT(\"hi\")"),
    ("KURT", "=KURT(1,2,3,4,10)"),
    ("LAMBDA", "=SUM(MAP(B1:B4,LAMBDA(x,x*2)))"),
    ("LARGE", "=LARGE(B1:B4,1)"),
    ("LCM", "=LCM(4,6)"),
    ("LEFT", "=LEFT(\"hello\",2)"),
    ("LEN", "=LEN(\"hello\")"),
    ("LET", "=LET(x,10,y,x*2,x+y)"),
    ("LN", "=LN(1)"),
    ("LOG", "=LOG(8,2)"),
    ("LOG10", "=LOG10(100)"),
    ("LOWER", "=LOWER(\"AB\")"),
    ("MAP", "=SUM(MAP(B1:B4,LAMBDA(x,x*2)))"),
    ("MATCH", "=MATCH(\"South\",A1:A4,0)"),
    ("MAX", "=MAX(B1:B4)"),
    ("MAXA", "=MAXA(1,TRUE)"),
    ("MEDIAN", "=MEDIAN(1,5,9)"),
    ("MID", "=MID(\"hello\",2,2)"),
    ("MIN", "=MIN(B1:B4)"),
    ("MINA", "=MINA(5,FALSE)"),
    ("MINUTE", "=MINUTE(0.25)"),
    ("MOD", "=MOD(7,3)"),
    ("MODE", "=MODE(B1:B4)"),
    ("MODE.SNGL", "=MODE.SNGL(B1:B4)"),
    ("MONTH", "=MONTH(DATE(2026,7,1))"),
    ("MROUND", "=MROUND(7,5)"),
    ("N", "=N(TRUE)"),
    (
        "NETWORKDAYS",
        "=NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,10))",
    ),
    ("NOMINAL", "=NOMINAL(0.1,4)"),
    ("NOT", "=NOT(FALSE)"),
    ("NOW", "=NOW()"),
    ("NPER", "=NPER(0.05,-100,1000)"),
    ("NPV", "=NPV(0.1,100,100)"),
    ("NUMBERVALUE", "=NUMBERVALUE(\"1,234.5\")"),
    ("ODD", "=ODD(2)"),
    ("OFFSET", "=OFFSET(B1,2,0)"),
    ("OR", "=OR(FALSE,TRUE)"),
    ("PERCENTILE", "=PERCENTILE(B1:B4,0.5)"),
    ("PERMUT", "=PERMUT(5,2)"),
    ("PI", "=PI()"),
    ("PMT", "=PMT(0.05,12,1000)"),
    ("POWER", "=POWER(2,3)"),
    ("PRODUCT", "=PRODUCT(2,3,4)"),
    ("PROPER", "=PROPER(\"hello world\")"),
    ("PV", "=PV(0.1,1,-110)"),
    ("QUARTILE", "=QUARTILE(B1:B4,2)"),
    ("QUARTILE.INC", "=QUARTILE.INC(B1:B4,1)"),
    ("QUOTIENT", "=QUOTIENT(7,2)"),
    ("RADIANS", "=RADIANS(180)"),
    ("RANK", "=RANK(20,B1:B4)"),
    ("RANK.AVG", "=RANK.AVG(20,B1:B4)"),
    ("RANK.EQ", "=RANK.EQ(20,B1:B4)"),
    ("RATE", "=RATE(12,-100,1000)"),
    ("REDUCE", "=REDUCE(0,B1:B4,LAMBDA(acc,x,acc+x))"),
    ("REPLACE", "=REPLACE(\"abc\",2,1,\"X\")"),
    ("REPT", "=REPT(\"a\",3)"),
    ("RIGHT", "=RIGHT(\"hello\",2)"),
    ("ROUND", "=ROUND(1.2345,2)"),
    ("ROUNDDOWN", "=ROUNDDOWN(1.99,1)"),
    ("ROUNDUP", "=ROUNDUP(1.01,1)"),
    ("SCAN", "=INDEX(SCAN(0,B1:B4,LAMBDA(acc,x,acc+x)),4)"),
    ("SEARCH", "=SEARCH(\"B\",\"abc\")"),
    ("SECOND", "=SECOND(0)"),
    ("SIGN", "=SIGN(-7)"),
    ("SIN", "=SIN(0)"),
    ("SINH", "=SINH(0)"),
    ("SKEW", "=SKEW(1,2,3,10)"),
    ("SLN", "=SLN(1000,100,3)"),
    ("SMALL", "=SMALL(B1:B4,1)"),
    ("SORT", "=INDEX(SORT(B1:B4),1)"),
    ("SQRT", "=SQRT(9)"),
    ("STDEV", "=STDEV(B1:B4)"),
    ("STDEV.P", "=STDEV.P(B1:B4)"),
    ("STDEV.S", "=STDEV.S(B1:B4)"),
    ("STDEVP", "=STDEVP(B1:B4)"),
    ("SUBSTITUTE", "=SUBSTITUTE(\"aab\",\"a\",\"x\")"),
    ("SUBTOTAL", "=SUBTOTAL(9,B1:B4)"),
    ("SUM", "=SUM(B1:B4)"),
    ("SUMIF", "=SUMIF(A1:A4,\"North\",B1:B4)"),
    ("SUMIFS", "=SUMIFS(B1:B4,A1:A4,\"North\",C1:C4,\">10\")"),
    ("SUMPRODUCT", "=SUMPRODUCT(B1:B4,C1:C4)"),
    ("SUMSQ", "=SUMSQ(3,4)"),
    ("SWITCH", "=SWITCH(2,1,\"a\",2,\"b\",\"c\")"),
    ("SYD", "=SYD(1000,100,3,1)"),
    ("T", "=T(\"ok\")"),
    ("TAN", "=TAN(0)"),
    ("TANH", "=TANH(0)"),
    ("TEXT", "=TEXT(12.5,\"0.00\")"),
    ("TEXTAFTER", "=TEXTAFTER(\"a-b-c\",\"-\")"),
    ("TEXTBEFORE", "=TEXTBEFORE(\"a-b-c\",\"-\")"),
    ("TEXTJOIN", "=TEXTJOIN(\",\",TRUE,\"a\",\"\",\"b\")"),
    ("TEXTSPLIT", "=INDEX(TEXTSPLIT(\"a,b,c\",\",\"),2)"),
    ("TIME", "=TIME(12,0,0)"),
    ("TODAY", "=TODAY()"),
    ("TRANSPOSE", "=SUM(TRANSPOSE(B1:B4))"),
    ("TRIM", "=TRIM(\"  a  b  \")"),
    ("TRUNC", "=TRUNC(3.9)"),
    ("TYPE", "=TYPE(\"hi\")"),
    ("UNICHAR", "=UNICHAR(65)"),
    ("UNICODE", "=UNICODE(\"A\")"),
    ("UNIQUE", "=COUNTA(UNIQUE(A1:A4))"),
    ("UPPER", "=UPPER(\"ab\")"),
    ("VALUE", "=VALUE(\"42.5\")"),
    ("VAR", "=VAR(B1:B4)"),
    ("VAR.P", "=VAR.P(B1:B4)"),
    ("VAR.S", "=VAR.S(B1:B4)"),
    ("VARP", "=VARP(B1:B4)"),
    ("VLOOKUP", "=VLOOKUP(\"South\",A1:C4,3,FALSE)"),
    ("WEEKDAY", "=WEEKDAY(DATE(2026,1,5))"),
    (
        "XIRR",
        "=XIRR(-100,60,60,DATE(2026,1,1),DATE(2027,1,1),DATE(2028,1,1))",
    ),
    ("XLOOKUP", "=XLOOKUP(\"East\",A1:A4,C1:C4)"),
    ("XOR", "=XOR(TRUE,FALSE)"),
    ("YEAR", "=YEAR(DATE(2026,1,5))"),
];

#[test]
fn every_advertised_function_dispatches_without_name_error() -> AppResult<()> {
    let sheet = sample_sheet()?;
    assert_eq!(
        SAMPLES.len(),
        FUNCTION_NAMES.len(),
        "sample table must cover every FUNCTION_NAMES entry"
    );
    let mut failures = Vec::new();
    for &(name, formula) in SAMPLES {
        match eval_sheet_formula(&sheet, formula) {
            Err(e) => failures.push(format!("{name} ({formula}) parse err: {e}")),
            Ok(Value::Error(FormulaError::NameError)) => {
                failures.push(format!("{name} ({formula}) -> #NAME?"));
            }
            Ok(Value::Error(FormulaError::ValueError)) => {
                failures.push(format!("{name} ({formula}) -> #VALUE!"));
            }
            Ok(_) => {}
        }
    }
    assert_eq!(
        failures,
        Vec::<String>::new(),
        "failing functions: {failures:#?}"
    );
    Ok(())
}

#[test]
fn nested_combinations_operators_and_error_propagation() -> AppResult<()> {
    let sheet = sample_sheet()?;
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(STDEV.P(B1:B4),2)")?,
        Value::Number(7.07)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=IF(ISEVEN(COMBIN(5,2)),SUMPRODUCT(B1:B2,C1:C2),0)")?,
        Value::Number(250.0)
    );
    assert_eq!(
        eval_sheet_formula(
            &sheet,
            "=CONCAT(UPPER(LEFT(\"north\",1)),\":\",DOLLAR(SUMIF(A1:A4,\"North\",B1:B4),2))"
        )?,
        Value::Text("N:$40.00".to_owned())
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=IFERROR(ABS(1/0),CHOOSE(2,10,20,30))")?,
        Value::Number(20.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=BASE(BITXOR(6,3),2,4)")?,
        Value::Text("0101".to_owned())
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(UNIQUE(B1:B4))")?,
        Value::Number(60.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ISERROR(ROUND(1/0,2))")?,
        Value::Bool(true)
    );
    assert_eq!(
        evaluate("\"a\" & \"\"\"b\"\"\" & \" \" & (2^3 + 50%)")?,
        Value::Text("a\"b\" 8.5".to_owned())
    );

    // Cross-sheet formula combination.
    let mut s2 = Sheet::new(vec!["k".to_owned()], vec![]);
    s2.set_input("A1", "100")?;
    let mut wb = Workbook::new("Main".to_owned(), sheet);
    wb.add_sheet("Other", s2)?;
    assert_eq!(
        eval_workbook_formula(&wb, "=Other!A1 + SUM(B1:B4)")?,
        Value::Number(180.0)
    );
    Ok(())
}
