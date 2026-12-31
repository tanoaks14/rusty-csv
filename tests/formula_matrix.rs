//! Exhaustive integration matrix covering all 485 built-in Excel functions,
//! nested combinations, error propagation, dynamic arrays, structured refs, and cross-sheet refs.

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
    // Wave 5 parity additions (+51 functions).
    ("ARABIC", "=ARABIC(\"XLII\")"),
    ("ARRAYTOTEXT", "=ARRAYTOTEXT(1,2,3)"),
    (
        "AVERAGEIFS",
        "=AVERAGEIFS(B1:B4,A1:A4,\"North\",C1:C4,\">1\")",
    ),
    ("CHOOSECOLS", "=INDEX(CHOOSECOLS(B1:B4,1,3),2)"),
    ("CHOOSEROWS", "=INDEX(CHOOSEROWS(B1:B4,1,-1),2)"),
    ("CONFIDENCE.NORM", "=CONFIDENCE.NORM(0.05,10,100)"),
    ("CONVERT", "=CONVERT(1,\"km\",\"m\")"),
    ("CORREL", "=CORREL(B1:B4,C1:C4)"),
    ("COVARIANCE.P", "=COVARIANCE.P(B1:B4,C1:C4)"),
    ("COVARIANCE.S", "=COVARIANCE.S(B1:B4,C1:C4)"),
    ("DATEVALUE", "=DATEVALUE(\"2026-01-05\")"),
    ("DELTA", "=DELTA(5,5)"),
    ("DROP", "=SUM(DROP(B1:B4,2))"),
    ("ERROR.TYPE", "=ERROR.TYPE(1/0)"),
    ("FISHER", "=FISHER(0.5)"),
    ("FISHERINV", "=FISHERINV(0.5)"),
    ("FORECAST", "=FORECAST(25,B1:B4,C1:C4)"),
    ("FORECAST.LINEAR", "=FORECAST.LINEAR(25,B1:B4,C1:C4)"),
    ("GESTEP", "=GESTEP(5,3)"),
    ("HLOOKUP", "=HLOOKUP(\"North\",A1:C4,2,FALSE)"),
    ("HSTACK", "=SUM(HSTACK(B1:B2,C1:C2))"),
    ("INTERCEPT", "=INTERCEPT(B1:B4,C1:C4)"),
    ("ISERR", "=ISERR(1/0)"),
    ("ISNONTEXT", "=ISNONTEXT(42)"),
    ("MAXIFS", "=MAXIFS(B1:B4,A1:A4,\"North\",C1:C4,\">1\")"),
    ("MINIFS", "=MINIFS(B1:B4,A1:A4,\"North\",C1:C4,\">1\")"),
    ("NA", "=NA()"),
    ("NORM.DIST", "=NORM.DIST(0,0,1,TRUE)"),
    ("NORM.INV", "=NORM.INV(0.5,100,15)"),
    ("NORM.S.DIST", "=NORM.S.DIST(0,TRUE)"),
    ("NORM.S.INV", "=NORM.S.INV(0.975)"),
    ("PERCENTILE.EXC", "=PERCENTILE.EXC(B1:B4,0.5)"),
    ("PERCENTILE.INC", "=PERCENTILE.INC(B1:B4,0.5)"),
    ("PERCENTRANK", "=PERCENTRANK(B1:B4,20)"),
    ("PERCENTRANK.INC", "=PERCENTRANK.INC(B1:B4,20)"),
    ("QUARTILE.EXC", "=QUARTILE.EXC(B1:B4,2)"),
    ("ROMAN", "=ROMAN(42)"),
    ("RSQ", "=RSQ(B1:B4,C1:C4)"),
    ("SEQUENCE", "=SUM(SEQUENCE(4))"),
    ("SLOPE", "=SLOPE(B1:B4,C1:C4)"),
    ("STANDARDIZE", "=STANDARDIZE(12,10,2)"),
    ("STEYX", "=STEYX(B1:B4,C1:C4)"),
    ("TAKE", "=SUM(TAKE(B1:B4,2))"),
    ("TIMEVALUE", "=TIMEVALUE(\"12:00:00\")"),
    ("TOCOL", "=SUM(TOCOL(B1:B4))"),
    ("TOROW", "=SUM(TOROW(B1:B4))"),
    ("VALUETOTEXT", "=VALUETOTEXT(\"hi\",1)"),
    ("VSTACK", "=SUM(VSTACK(B1:B2,B3:B4))"),
    ("WEEKNUM", "=WEEKNUM(DATE(2026,1,5))"),
    ("WORKDAY", "=WORKDAY(DATE(2026,1,5),5)"),
    ("XMATCH", "=XMATCH(25,C1:C4,-1)"),
    // Wave 6 parity additions (+37 functions: distributions, financial, paired-array).
    ("BETA.DIST", "=BETA.DIST(0.5,2,2,TRUE)"),
    ("BINOM.DIST", "=BINOM.DIST(2,5,0.5,FALSE)"),
    ("BINOM.DIST.RANGE", "=BINOM.DIST.RANGE(5,0.5,2,3)"),
    ("CHISQ.DIST", "=CHISQ.DIST(3,2,TRUE)"),
    ("CHISQ.DIST.RT", "=CHISQ.DIST.RT(3,2)"),
    ("CUMIPMT", "=CUMIPMT(0.05,12,1000,1,6,0)"),
    ("CUMPRINC", "=CUMPRINC(0.05,12,1000,1,6,0)"),
    ("DOLLARDE", "=DOLLARDE(1.02,16)"),
    ("DOLLARFR", "=DOLLARFR(1.125,16)"),
    ("EXPON.DIST", "=EXPON.DIST(1,2,TRUE)"),
    ("F.DIST", "=F.DIST(2,3,4,TRUE)"),
    ("F.DIST.RT", "=F.DIST.RT(2,3,4)"),
    ("FACTDOUBLE", "=FACTDOUBLE(6)"),
    ("FVSCHEDULE", "=FVSCHEDULE(100,C1:C2)"),
    ("GAMMA", "=GAMMA(5)"),
    ("GAMMA.DIST", "=GAMMA.DIST(2,3,1,TRUE)"),
    ("GAMMALN", "=GAMMALN(5)"),
    ("HYPGEOM.DIST", "=HYPGEOM.DIST(1,2,3,6,FALSE)"),
    ("IPMT", "=IPMT(0.05,1,12,1000)"),
    ("LOGNORM.DIST", "=LOGNORM.DIST(1,0,1,TRUE)"),
    ("LOGNORM.INV", "=LOGNORM.INV(0.5,0,1)"),
    ("MIRR", "=MIRR(B1:B4,0.1,0.12)"),
    ("MULTINOMIAL", "=MULTINOMIAL(2,3,4)"),
    ("NEGBINOM.DIST", "=NEGBINOM.DIST(2,3,0.5,FALSE)"),
    ("PDURATION", "=PDURATION(0.1,100,200)"),
    ("POISSON.DIST", "=POISSON.DIST(2,3,FALSE)"),
    ("PPMT", "=PPMT(0.05,1,12,1000)"),
    ("RRI", "=RRI(2,100,121)"),
    ("SUMX2MY2", "=SUMX2MY2(B1:B4,C1:C4)"),
    ("SUMX2PY2", "=SUMX2PY2(B1:B4,C1:C4)"),
    ("SUMXMY2", "=SUMXMY2(B1:B4,C1:C4)"),
    ("T.DIST", "=T.DIST(0,5,TRUE)"),
    ("T.DIST.2T", "=T.DIST.2T(2,5)"),
    ("T.DIST.RT", "=T.DIST.RT(2,5)"),
    ("TRIMMEAN", "=TRIMMEAN(B1:B4,0.5)"),
    ("WEIBULL.DIST", "=WEIBULL.DIST(2,2,3,TRUE)"),
    ("XNPV", "=XNPV(0.1,B1:B4,C1:C4)"),
    // Wave 7 parity additions (+48 functions: base conv, complex, trig recip, ERF, intl dates).
    ("ACOSH", "=ACOSH(2)"),
    ("ACOT", "=ACOT(1)"),
    ("ACOTH", "=ACOTH(2)"),
    ("ASINH", "=ASINH(1)"),
    ("ATANH", "=ATANH(0.5)"),
    ("BIN2DEC", "=BIN2DEC(\"1010\")"),
    ("BIN2HEX", "=BIN2HEX(\"1010\")"),
    ("BIN2OCT", "=BIN2OCT(\"1010\")"),
    ("COMPLEX", "=COMPLEX(3,4)"),
    ("COT", "=COT(1)"),
    ("COTH", "=COTH(1)"),
    ("CSC", "=CSC(1)"),
    ("CSCH", "=CSCH(1)"),
    ("DAYS360", "=DAYS360(DATE(2026,1,1),DATE(2026,7,1))"),
    ("DEC2BIN", "=DEC2BIN(10,8)"),
    ("DEC2HEX", "=DEC2HEX(255)"),
    ("DEC2OCT", "=DEC2OCT(64)"),
    ("DECIMAL", "=DECIMAL(\"FF\",16)"),
    ("ERF", "=ERF(1)"),
    ("ERF.PRECISE", "=ERF.PRECISE(1)"),
    ("ERFC", "=ERFC(1)"),
    ("ERFC.PRECISE", "=ERFC.PRECISE(1)"),
    ("HEX2BIN", "=HEX2BIN(\"A\")"),
    ("HEX2DEC", "=HEX2DEC(\"FF\")"),
    ("HEX2OCT", "=HEX2OCT(\"FF\")"),
    ("IMABS", "=IMABS(\"3+4i\")"),
    ("IMAGINARY", "=IMAGINARY(\"3+4i\")"),
    ("IMARGUMENT", "=IMARGUMENT(\"1+i\")"),
    ("IMCONJUGATE", "=IMCONJUGATE(\"3+4i\")"),
    ("IMDIV", "=IMDIV(\"4+2i\",\"1+i\")"),
    ("IMEXP", "=IMEXP(\"0+0i\")"),
    ("IMLN", "=IMLN(\"1+0i\")"),
    ("IMPOWER", "=IMPOWER(\"1+i\",2)"),
    ("IMPRODUCT", "=IMPRODUCT(\"1+2i\",\"3+4i\")"),
    ("IMREAL", "=IMREAL(\"3+4i\")"),
    ("IMSQRT", "=IMSQRT(\"3+4i\")"),
    ("IMSUB", "=IMSUB(\"5+3i\",\"2+1i\")"),
    ("IMSUM", "=IMSUM(\"1+2i\",\"3+4i\")"),
    (
        "NETWORKDAYS.INTL",
        "=NETWORKDAYS.INTL(DATE(2026,1,1),DATE(2026,1,10),7)",
    ),
    ("OCT2BIN", "=OCT2BIN(\"12\")"),
    ("OCT2DEC", "=OCT2DEC(\"12\")"),
    ("OCT2HEX", "=OCT2HEX(\"12\")"),
    ("SEC", "=SEC(0)"),
    ("SECH", "=SECH(0)"),
    ("SERIESSUM", "=SERIESSUM(2,0,1,1,2,3)"),
    ("SQRTPI", "=SQRTPI(2)"),
    ("WORKDAY.INTL", "=WORKDAY.INTL(DATE(2026,1,5),5,11)"),
    ("YEARFRAC", "=YEARFRAC(DATE(2026,1,1),DATE(2027,1,1),3)"),
    // Wave 8 parity additions (+40 functions: DB, bond/T-bill, inverse dists, Z/T test, refs).
    ("ACCRINTM", "=ACCRINTM(100,465,0.1,1000)"),
    ("ADDRESS", "=ADDRESS(2,3,1)"),
    ("CHISQ.INV", "=CHISQ.INV(0.5,2)"),
    ("CHISQ.INV.RT", "=CHISQ.INV.RT(0.05,2)"),
    ("COLUMN", "=COLUMN(C2)"),
    ("COLUMNS", "=COLUMNS(A1:C4)"),
    ("DAVERAGE", "=DAVERAGE(A1:C4,2,A1:A2)"),
    ("DB", "=DB(1000,100,5,1)"),
    ("DCOUNT", "=DCOUNT(A1:C4,2,A1:A2)"),
    ("DCOUNTA", "=DCOUNTA(A1:C4,1,A1:A2)"),
    ("DGET", "=DGET(A1:C4,2,A1:A2)"),
    ("DISC", "=DISC(100,200,98,100)"),
    ("DMAX", "=DMAX(A1:C4,2,A1:A2)"),
    ("DMIN", "=DMIN(A1:C4,2,A1:A2)"),
    ("DPRODUCT", "=DPRODUCT(A1:C4,2,A1:A2)"),
    ("DSUM", "=DSUM(A1:C4,2,A1:A2)"),
    ("GAMMA.INV", "=GAMMA.INV(0.5,2,1)"),
    ("GAUSS", "=GAUSS(0)"),
    ("INTRATE", "=INTRATE(100,200,98,100)"),
    ("ISPMT", "=ISPMT(0.1,1,4,1000)"),
    ("MODE.MULT", "=INDEX(MODE.MULT(B1:B4),1)"),
    ("PERCENTRANK.EXC", "=PERCENTRANK.EXC(B1:B4,20)"),
    ("PHI", "=PHI(0)"),
    ("PRICEMAT", "=PRICEMAT(150,465,100,0.08,0.09)"),
    ("RECEIVED", "=RECEIVED(100,200,98,0.05)"),
    ("ROW", "=ROW(C5)"),
    ("ROWS", "=ROWS(A1:C4)"),
    ("SKEW.P", "=SKEW.P(B1:B4)"),
    ("STDEVA", "=STDEVA(1,2,TRUE)"),
    ("STDEVPA", "=STDEVPA(1,2,TRUE)"),
    ("T.INV", "=T.INV(0.95,10)"),
    ("T.INV.2T", "=T.INV.2T(0.05,10)"),
    ("T.TEST", "=T.TEST(B1:B4,C1:C4,2,2)"),
    ("TBILLEQ", "=TBILLEQ(100,200,0.05)"),
    ("TBILLPRICE", "=TBILLPRICE(100,200,0.05)"),
    ("TBILLYIELD", "=TBILLYIELD(100,200,98)"),
    ("VARA", "=VARA(1,2,TRUE)"),
    ("VARPA", "=VARPA(1,2,TRUE)"),
    ("YIELDMAT", "=YIELDMAT(150,465,100,0.08,99)"),
    ("Z.TEST", "=Z.TEST(B1:B4,20)"),
    // Wave 9 parity additions (+45 functions: Excel 365, inverse dists, tests, complex trig/log, math).
    ("BETA.INV", "=BETA.INV(0.5,2,2)"),
    ("BINOM.INV", "=BINOM.INV(10,0.5,0.5)"),
    ("BITLSHIFT", "=BITLSHIFT(4,2)"),
    ("BITRSHIFT", "=BITRSHIFT(16,2)"),
    ("BYCOL", "=SUM(BYCOL(B1:B4,LAMBDA(x,x+1)))"),
    ("CEILING.PRECISE", "=CEILING.PRECISE(2.3,1)"),
    ("CHISQ.TEST", "=CHISQ.TEST(B1:B4,C1:C4)"),
    ("COMBINA", "=COMBINA(4,3)"),
    ("CONCATENATE", "=CONCATENATE(\"a\",\"b\")"),
    ("CONFIDENCE.T", "=CONFIDENCE.T(0.05,10,16)"),
    ("COUPDAYS", "=COUPDAYS(100,465,2)"),
    ("COUPNUM", "=COUPNUM(100,465,2)"),
    ("COVAR", "=COVAR(B1:B4,C1:C4)"),
    ("CRITBINOM", "=CRITBINOM(10,0.5,0.5)"),
    ("EXPAND", "=SUM(EXPAND(B1:B2,4,1,1))"),
    ("F.INV", "=F.INV(0.5,3,4)"),
    ("F.INV.RT", "=F.INV.RT(0.05,3,4)"),
    ("F.TEST", "=F.TEST(B1:B4,C1:C4)"),
    ("FALSE", "=FALSE()"),
    ("FLOOR.MATH", "=FLOOR.MATH(-3.2,1)"),
    ("FLOOR.PRECISE", "=FLOOR.PRECISE(-3.2,1)"),
    ("FREQUENCY", "=INDEX(FREQUENCY(B1:B4,C1:C2),1)"),
    ("GAMMALN.PRECISE", "=GAMMALN.PRECISE(5)"),
    ("IMCOS", "=IMCOS(\"0\")"),
    ("IMCOSH", "=IMCOSH(\"0\")"),
    ("IMLOG10", "=IMLOG10(\"100\")"),
    ("IMLOG2", "=IMLOG2(\"8\")"),
    ("IMSIN", "=IMSIN(\"0\")"),
    ("IMSINH", "=IMSINH(\"0\")"),
    ("IMTAN", "=IMTAN(\"0\")"),
    ("ISO.CEILING", "=ISO.CEILING(2.3,1)"),
    ("LOOKUP", "=LOOKUP(12,C1:C4,B1:B4)"),
    ("MAKEARRAY", "=SUM(MAKEARRAY(2,2,LAMBDA(r,c,r+c)))"),
    ("PEARSON", "=PEARSON(B1:B4,C1:C4)"),
    ("PERMUTATIONA", "=PERMUTATIONA(3,2)"),
    ("PRICEDISC", "=PRICEDISC(100,200,0.05,100)"),
    ("PROB", "=PROB(1,1,1)"),
    ("RAND", "=RAND()"),
    ("RANDBETWEEN", "=RANDBETWEEN(1,10)"),
    ("SORTBY", "=INDEX(SORTBY(A1:A4,C1:C4,-1),1)"),
    ("TREND", "=TREND(B1:B4,C1:C4,10)"),
    ("TRUE", "=TRUE()"),
    ("WRAPCOLS", "=SUM(WRAPCOLS(B1:B3,2,0))"),
    ("WRAPROWS", "=SUM(WRAPROWS(B1:B3,2,0))"),
    ("YIELDDISC", "=YIELDDISC(100,200,98,100)"),
    // Wave 10 parity additions (+80 functions: compat aliases, Bessel, complex recip, matrix, reg, bonds, DB, byte-text, info).
    ("ACCRINT", "=ACCRINT(0,90,180,0.08,1000,2,0)"),
    ("AMORDEGRC", "=AMORDEGRC(2400,100,200,300,1,0.15,1)"),
    ("AMORLINC", "=AMORLINC(2400,100,200,300,1,0.15,1)"),
    ("AREAS", "=AREAS(B1:B4)"),
    ("BESSELI", "=BESSELI(1.5,1)"),
    ("BESSELJ", "=BESSELJ(1.5,1)"),
    ("BESSELK", "=BESSELK(1.5,1)"),
    ("BESSELY", "=BESSELY(1.5,1)"),
    ("BETADIST", "=BETADIST(0.5,2,3)"),
    ("BETAINV", "=BETAINV(0.5,2,2)"),
    ("BINOMDIST", "=BINOMDIST(2,5,0.5,TRUE)"),
    ("CELL", "=CELL(\"row\",B2)"),
    ("CHIDIST", "=CHIDIST(3.84,1)"),
    ("CHIINV", "=CHIINV(0.05,1)"),
    ("CHITEST", "=CHITEST(B1:B4,C1:C4)"),
    ("CONFIDENCE", "=CONFIDENCE(0.05,10,16)"),
    ("COUPDAYBS", "=COUPDAYBS(100,465,2)"),
    ("COUPDAYSNC", "=COUPDAYSNC(100,465,2)"),
    ("COUPNCD", "=COUPNCD(100,465,2)"),
    ("COUPPCD", "=COUPPCD(100,465,2)"),
    ("DSTDEV", "=DSTDEV(A1:C4,2,A1:A2)"),
    ("DSTDEVP", "=DSTDEVP(A1:C4,2,A1:A2)"),
    ("DURATION", "=DURATION(0,1800,0.08,0.08,2,0)"),
    ("DVAR", "=DVAR(A1:C4,2,A1:A2)"),
    ("DVARP", "=DVARP(A1:C4,2,A1:A2)"),
    ("ENCODEURL", "=ENCODEURL(\"a b/c\")"),
    ("EXPONDIST", "=EXPONDIST(1,1,TRUE)"),
    ("FDIST", "=FDIST(2,3,4)"),
    ("FINDB", "=FINDB(\"b\",\"abc\")"),
    ("FINV", "=FINV(0.05,3,4)"),
    ("FTEST", "=FTEST(B1:B4,C1:C4)"),
    ("GAMMADIST", "=GAMMADIST(2,2,1,TRUE)"),
    ("GAMMAINV", "=GAMMAINV(0.5,2,1)"),
    ("GROUPBY", "=INDEX(GROUPBY(A1:A4,B1:B4,\"SUM\"),2)"),
    ("GROWTH", "=GROWTH(C1:C4,B1:B4,25)"),
    ("HYPERLINK", "=HYPERLINK(\"https://example.com\",\"go\")"),
    ("HYPGEOMDIST", "=HYPGEOMDIST(1,4,8,20)"),
    ("IMCOT", "=IMCOT(\"1+i\")"),
    ("IMCSC", "=IMCSC(\"1+i\")"),
    ("IMCSCH", "=IMCSCH(\"1+i\")"),
    ("IMSEC", "=IMSEC(\"0\")"),
    ("IMSECH", "=IMSECH(\"0\")"),
    ("INFO", "=INFO(\"system\")"),
    ("ISFORMULA", "=ISFORMULA(B1)"),
    ("ISOMITTED", "=ISOMITTED()"),
    ("ISREF", "=ISREF(B1)"),
    ("LEFTB", "=LEFTB(\"hello\",2)"),
    ("LENB", "=LENB(\"hello\")"),
    ("LINEST", "=INDEX(LINEST(C1:C4,B1:B4),1)"),
    ("LOGEST", "=INDEX(LOGEST(C1:C4,B1:B4),1)"),
    ("LOGINV", "=LOGINV(0.5,0,1)"),
    ("LOGNORMDIST", "=LOGNORMDIST(1,0,1)"),
    ("MDETERM", "=MDETERM(B1:C2)"),
    ("MDURATION", "=MDURATION(0,1800,0.08,0.08,2,0)"),
    ("MIDB", "=MIDB(\"hello\",2,2)"),
    ("MINVERSE", "=INDEX(MINVERSE(B3:C4),1)"),
    ("MMULT", "=INDEX(MMULT(B1:C2,MUNIT(2)),1)"),
    ("MUNIT", "=SUM(MUNIT(3))"),
    ("NEGBINOMDIST", "=NEGBINOMDIST(2,3,0.5)"),
    ("NORMDIST", "=NORMDIST(0,0,1,TRUE)"),
    ("NORMINV", "=NORMINV(0.5,0,1)"),
    ("NORMSDIST", "=NORMSDIST(0)"),
    ("NORMSINV", "=NORMSINV(0.5)"),
    ("PERCENTOF", "=PERCENTOF(B1:B2,B1:B4)"),
    ("POISSON", "=POISSON(2,3,TRUE)"),
    ("PRICE", "=PRICE(0,1800,0.08,0.08,100,2,0)"),
    ("RANDARRAY", "=SUM(RANDARRAY(2,2,1,1,TRUE))"),
    ("REPLACEB", "=REPLACEB(\"hello\",2,2,\"XX\")"),
    ("RIGHTB", "=RIGHTB(\"hello\",2)"),
    ("SEARCHB", "=SEARCHB(\"B\",\"abc\")"),
    ("SHEET", "=SHEET()"),
    ("SHEETS", "=SHEETS()"),
    ("TDIST", "=TDIST(1.5,10,2)"),
    ("TINV", "=TINV(0.05,10)"),
    ("TRIMRANGE", "=SUM(TRIMRANGE(B1:B4))"),
    ("TTEST", "=TTEST(B1:B4,C1:C4,2,2)"),
    ("VDB", "=VDB(1000,100,5,0,1)"),
    ("WEIBULL", "=WEIBULL(2,2,2,TRUE)"),
    ("YIELD", "=YIELD(0,1800,0.08,100,100,2,0)"),
    ("ZTEST", "=ZTEST(B1:B4,20)"),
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

#[test]
fn wave5_scalar_value_assertions() -> AppResult<()> {
    assert_eq!(evaluate("ROMAN(1999)")?, Value::Text("MCMXCIX".to_owned()));
    assert_eq!(evaluate("ARABIC(\"MCMXCIX\")")?, Value::Number(1999.0));
    assert_eq!(evaluate("CONVERT(100,\"C\",\"F\")")?, Value::Number(212.0));
    assert_eq!(
        evaluate("CONVERT(1,\"mi\",\"km\")")?,
        Value::Number(1.609_344)
    );
    assert_eq!(evaluate("DELTA(3,3)")?, Value::Number(1.0));
    assert_eq!(evaluate("GESTEP(2,5)")?, Value::Number(0.0));
    assert_eq!(evaluate("ISERR(NA())")?, Value::Bool(false));
    assert_eq!(evaluate("ISERR(1/0)")?, Value::Bool(true));
    assert_eq!(evaluate("ERROR.TYPE(1/0)")?, Value::Number(2.0));
    assert_eq!(evaluate("ERROR.TYPE(NA())")?, Value::Number(7.0));
    assert_eq!(evaluate("STANDARDIZE(14,10,2)")?, Value::Number(2.0));
    assert_eq!(evaluate("SUM(SEQUENCE(5,1,2,2))")?, Value::Number(30.0));
    Ok(())
}

#[test]
fn wave5_range_value_assertions() -> AppResult<()> {
    let sheet = sample_sheet()?;
    assert_eq!(
        eval_sheet_formula(&sheet, "=AVERAGEIFS(B1:B4,A1:A4,\"North\")")?,
        Value::Number(20.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=MAXIFS(B1:B4,A1:A4,\"North\")")?,
        Value::Number(30.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=MINIFS(B1:B4,A1:A4,\"North\")")?,
        Value::Number(10.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SLOPE(C1:C4,C1:C4)")?,
        Value::Number(1.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=CORREL(C1:C4,C1:C4)")?,
        Value::Number(1.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(TAKE(B1:B4,-2))")?,
        Value::Number(50.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(DROP(B1:B4,2))")?,
        Value::Number(50.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=XMATCH(12,C1:C4,1)")?,
        Value::Number(3.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=TIMEVALUE(\"06:00:00\")")?,
        Value::Number(0.25)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=VALUETOTEXT(\"hi\",1)")?,
        Value::Text("\"hi\"".to_owned())
    );
    Ok(())
}

#[test]
fn wave6_dist_fin_and_structured_refs() -> AppResult<()> {
    let mut sheet = sample_sheet()?;
    assert_eq!(evaluate("GAMMA(5)")?, Value::Number(24.0));
    assert_eq!(evaluate("FACTDOUBLE(6)")?, Value::Number(48.0));
    assert_eq!(evaluate("MULTINOMIAL(2,3,4)")?, Value::Number(1260.0));
    assert_eq!(evaluate("DOLLARDE(1.02,16)")?, Value::Number(1.125));
    assert_eq!(evaluate("DOLLARFR(1.125,16)")?, Value::Number(1.02));
    assert_eq!(evaluate("BINOM.DIST.RANGE(5,0.5,0,5)")?, Value::Number(1.0));
    assert_eq!(evaluate("T.DIST(0,5,TRUE)")?, Value::Number(0.5));
    assert_eq!(
        evaluate("ROUND(BETA.DIST(0.5,2,2,TRUE),12)")?,
        Value::Number(0.5)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUMXMY2(B1:B4,C1:C4)")?,
        Value::Number(350.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=TRIMMEAN(B1:B4,0.5)")?,
        Value::Number(20.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(Sales[qty])")?,
        Value::Number(80.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUMIF(Sales[cat],\"North\",Sales[qty])")?,
        Value::Number(40.0)
    );
    sheet.set_input("D1", "=[@qty]*[@price]")?;
    assert_eq!(eval_sheet_formula(&sheet, "=D1")?, Value::Number(50.0));
    let rri = eval_sheet_formula(&sheet, "=ROUND(RRI(2,100,121),4)")?;
    assert_eq!(rri, Value::Number(0.1));
    Ok(())
}

#[test]
fn wave7_base_and_complex() -> AppResult<()> {
    assert_eq!(evaluate("BIN2DEC(\"1010\")")?, Value::Number(10.0));
    assert_eq!(evaluate("DEC2HEX(255)")?, Value::Text("FF".to_owned()));
    assert_eq!(evaluate("DEC2BIN(5,4)")?, Value::Text("0101".to_owned()));
    assert_eq!(evaluate("HEX2DEC(\"FF\")")?, Value::Number(255.0));
    assert_eq!(evaluate("DECIMAL(\"FF\",16)")?, Value::Number(255.0));
    assert_eq!(evaluate("COMPLEX(3,-4)")?, Value::Text("3-4i".to_owned()));
    assert_eq!(evaluate("IMABS(\"3+4i\")")?, Value::Number(5.0));
    assert_eq!(
        evaluate("IMSUM(\"1+2i\",\"3+4i\")")?,
        Value::Text("4+6i".to_owned())
    );
    assert_eq!(
        evaluate("IMPRODUCT(\"1+2i\",\"3+4i\")")?,
        Value::Text("-5+10i".to_owned())
    );
    assert_eq!(
        evaluate("IMPOWER(\"1+i\",2)")?,
        Value::Text("2i".to_owned())
    );
    Ok(())
}

#[test]
fn wave7_trig_and_dates() -> AppResult<()> {
    assert_eq!(evaluate("SEC(0)")?, Value::Number(1.0));
    assert_eq!(evaluate("SECH(0)")?, Value::Number(1.0));
    assert_eq!(evaluate("SERIESSUM(2,0,1,1,2,3)")?, Value::Number(17.0));
    assert_eq!(
        evaluate("DAYS360(DATE(2026,1,1),DATE(2026,7,1))")?,
        Value::Number(180.0)
    );
    assert_eq!(
        evaluate("YEARFRAC(DATE(2026,1,1),DATE(2027,1,1),3)")?,
        Value::Number(1.0)
    );
    Ok(())
}

#[test]
fn wave8_db_and_refs() -> AppResult<()> {
    let mut s = Sheet::new(vec!["cat".into(), "qty".into(), "price".into()], vec![]);
    let rows = [
        ("cat", "qty", "price"),
        ("North", "10", "5"),
        ("South", "20", "10"),
        ("North", "30", "15"),
        ("cat", "", ""),
        ("North", "", ""),
    ];
    for (i, (a, b, c)) in rows.iter().enumerate() {
        let r = i + 1;
        s.set_input(&format!("A{r}"), a)?;
        s.set_input(&format!("B{r}"), b)?;
        s.set_input(&format!("C{r}"), c)?;
    }
    assert_eq!(
        eval_sheet_formula(&s, "=DSUM(A1:C4,\"qty\",A5:A6)")?,
        Value::Number(40.0)
    );
    assert_eq!(
        eval_sheet_formula(&s, "=DAVERAGE(A1:C4,\"qty\",A5:A6)")?,
        Value::Number(20.0)
    );
    assert_eq!(
        eval_sheet_formula(&s, "=DCOUNT(A1:C4,\"qty\",A5:A6)")?,
        Value::Number(2.0)
    );
    assert_eq!(
        eval_sheet_formula(&s, "=DMAX(A1:C4,\"qty\",A5:A6)")?,
        Value::Number(30.0)
    );
    assert_eq!(
        eval_sheet_formula(&s, "=DPRODUCT(A1:C4,\"qty\",A5:A6)")?,
        Value::Number(300.0)
    );
    assert_eq!(evaluate("ADDRESS(2,3,1)")?, Value::Text("$C$2".to_owned()));
    assert_eq!(evaluate("ADDRESS(2,3,4)")?, Value::Text("C2".to_owned()));
    assert_eq!(evaluate("ROW(B7)")?, Value::Number(7.0));
    assert_eq!(evaluate("COLUMN(C2)")?, Value::Number(3.0));
    assert_eq!(evaluate("ROWS(A1:C4)")?, Value::Number(4.0));
    assert_eq!(evaluate("COLUMNS(A1:C4)")?, Value::Number(3.0));
    Ok(())
}

#[test]
fn wave8_fin_and_inverse_dists() -> AppResult<()> {
    assert_eq!(evaluate("ISPMT(0.1,1,4,1000)")?, Value::Number(-75.0));
    assert_eq!(
        evaluate("ACCRINTM(100,465,0.1,1000)")?,
        Value::Number(100.0)
    );
    assert_eq!(evaluate("ROUND(GAUSS(0),6)")?, Value::Number(0.0));
    assert_eq!(evaluate("ROUND(PHI(0),6)")?, Value::Number(0.398_942));
    assert_eq!(
        evaluate("ROUND(CHISQ.DIST(CHISQ.INV(0.75,4),4,TRUE),4)")?,
        Value::Number(0.75)
    );
    assert_eq!(
        evaluate("ROUND(T.DIST(T.INV(0.95,10),10,TRUE),4)")?,
        Value::Number(0.95)
    );
    assert_eq!(
        evaluate("ROUND(GAMMA.DIST(GAMMA.INV(0.6,2,1),2,1,TRUE),4)")?,
        Value::Number(0.6)
    );
    Ok(())
}

#[test]
fn wave9_math_and_complex() -> AppResult<()> {
    assert_eq!(evaluate("TRUE()")?, Value::Bool(true));
    assert_eq!(evaluate("FALSE()")?, Value::Bool(false));
    assert_eq!(evaluate("BITLSHIFT(4,2)")?, Value::Number(16.0));
    assert_eq!(evaluate("BITRSHIFT(16,2)")?, Value::Number(4.0));
    assert_eq!(evaluate("FLOOR.MATH(-3.2,1)")?, Value::Number(-4.0));
    assert_eq!(evaluate("COMBINA(4,3)")?, Value::Number(20.0));
    assert_eq!(evaluate("PERMUTATIONA(3,2)")?, Value::Number(9.0));
    assert_eq!(evaluate("IMCOS(\"0\")")?, Value::Text("1".to_owned()));
    assert_eq!(evaluate("IMLOG10(\"100\")")?, Value::Text("2".to_owned()));
    assert_eq!(evaluate("IMLOG2(\"8\")")?, Value::Text("3".to_owned()));
    assert_eq!(evaluate("RANDBETWEEN(5,5)")?, Value::Number(5.0));
    assert_eq!(evaluate("COUPNUM(100,465,2)")?, Value::Number(2.0));
    assert_eq!(
        evaluate("ROUND(PRICEDISC(100,465,0.1,100),4)")?,
        Value::Number(90.0)
    );
    Ok(())
}

#[test]
fn wave9_stat_and_365() -> AppResult<()> {
    let sheet = sample_sheet()?;
    assert_eq!(evaluate("BINOM.INV(10,0.5,0.5)")?, Value::Number(5.0));
    assert_eq!(
        evaluate("ROUND(BETA.DIST(BETA.INV(0.6,2,3),2,3,TRUE),4)")?,
        Value::Number(0.6)
    );
    assert_eq!(
        evaluate("ROUND(F.DIST(F.INV(0.7,3,4),3,4,TRUE),4)")?,
        Value::Number(0.7)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=INDEX(FREQUENCY(B1:B4,C1:C2),1)")?,
        Value::Number(0.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=INDEX(FREQUENCY(B1:B4,C1:C2),2)")?,
        Value::Number(1.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(TREND(C1:C4,C1:C4,12),4)")?,
        Value::Number(12.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=LOOKUP(12,C1:C4,B1:B4)")?,
        Value::Number(20.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=INDEX(SORTBY(A1:A4,C1:C4,-1),1)")?,
        Value::Text("East".to_owned())
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(MAKEARRAY(2,2,LAMBDA(r,c,r+c)))")?,
        Value::Number(12.0)
    );
    Ok(())
}

#[test]
fn wave10_catalog_sorted_and_complete() {
    assert_eq!(FUNCTION_NAMES.len(), 485);
    assert!(FUNCTION_NAMES.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn wave10_compat_and_eng() -> AppResult<()> {
    assert_eq!(evaluate("ROUND(NORMSDIST(0),4)")?, Value::Number(0.5));
    assert_eq!(
        evaluate("ROUND(NORMDIST(0,0,1,TRUE),4)")?,
        Value::Number(0.5)
    );
    assert_eq!(evaluate("ROUND(BETADIST(0.5,2,2),4)")?, Value::Number(0.5));
    assert_eq!(evaluate("ROUND(TDIST(0,10,2),4)")?, Value::Number(1.0));
    assert_eq!(evaluate("ROUND(BESSELJ(0,0),6)")?, Value::Number(1.0));
    assert_eq!(evaluate("ROUND(BESSELI(0,0),6)")?, Value::Number(1.0));
    assert_eq!(evaluate("ROUND(BESSELJ(1,0),4)")?, Value::Number(0.7652));
    assert_eq!(evaluate("ROUND(BESSELY(1,0),4)")?, Value::Number(0.0883));
    assert_eq!(evaluate("ROUND(BESSELK(1,0),4)")?, Value::Number(0.421));
    assert_eq!(evaluate("IMSEC(\"0\")")?, Value::Text("1".to_owned()));
    assert_eq!(evaluate("IMSECH(\"0\")")?, Value::Text("1".to_owned()));
    Ok(())
}

#[test]
fn wave10_matrix_and_reg() -> AppResult<()> {
    let sheet = sample_sheet()?;
    assert_eq!(
        eval_sheet_formula(&sheet, "=SUM(MUNIT(4))")?,
        Value::Number(4.0)
    );
    // B1:C2 = [[10,5],[20,10]] -> det = 0; B3:C4 = [[30,15],[20,20]] -> det = 300
    assert_eq!(
        eval_sheet_formula(&sheet, "=MDETERM(B1:C2)")?,
        Value::Number(0.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(MDETERM(B3:C4),4)")?,
        Value::Number(300.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(INDEX(MINVERSE(B3:C4),1),4)")?,
        Value::Number(0.0667)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(INDEX(MMULT(B3:C4,MUNIT(2)),1),4)")?,
        Value::Number(30.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(PERCENTOF(B1:B2,B1:B4),4)")?,
        Value::Number(0.375)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ROUND(INDEX(LINEST(C1:C4,C1:C4),1),4)")?,
        Value::Number(1.0)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=INDEX(GROUPBY(A1:A4,B1:B4,\"SUM\"),2)")?,
        Value::Number(40.0)
    );
    Ok(())
}

#[test]
fn wave10_fin_db_and_text_info() -> AppResult<()> {
    let mut sheet = sample_sheet()?;
    sheet.set_input("D1", "=B1*2")?;
    assert_eq!(
        evaluate("ROUND(PRICE(0,1800,0.08,0.08,100,2,0),2)")?,
        Value::Number(100.0)
    );
    assert_eq!(
        evaluate("ROUND(YIELD(0,1800,0.08,100,100,2,0),4)")?,
        Value::Number(0.08)
    );
    assert_eq!(
        evaluate("ROUND(VDB(1000,100,5,0,1),2)")?,
        Value::Number(400.0)
    );
    assert_eq!(
        evaluate("ROUND(DURATION(0,1800,0.08,0.08,2,0)-MDURATION(0,1800,0.08,0.08,2,0)*(1.04),6)")?,
        Value::Number(0.0)
    );
    assert_eq!(evaluate("LENB(\"é\")")?, Value::Number(2.0));
    assert_eq!(
        evaluate("ENCODEURL(\"a b\")")?,
        Value::Text("a%20b".to_owned())
    );
    assert_eq!(
        evaluate("HYPERLINK(\"https://x\",\"lbl\")")?,
        Value::Text("lbl".to_owned())
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ISFORMULA(D1)")?,
        Value::Bool(true)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ISFORMULA(B1)")?,
        Value::Bool(false)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=ISREF(B1:C2)")?,
        Value::Bool(true)
    );
    assert_eq!(
        eval_sheet_formula(&sheet, "=CELL(\"col\",C2)")?,
        Value::Number(3.0)
    );
    Ok(())
}
