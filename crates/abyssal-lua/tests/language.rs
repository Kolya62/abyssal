// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What scripts can do, seen from outside.

#![allow(clippy::unwrap_used)]

use abyssal_lua::{Arithmetic, Host, Native, Result, Str, Value, Values, Vm};

/// A game with boxes that hold numbers.
#[derive(Debug)]
struct Game;

#[derive(Debug, Clone, PartialEq)]
enum Thing {
    Box(usize),
    /// A function of a box.
    Add(usize),
    Name(&'static str),
}

impl Host for Game {
    type Object = Thing;
    type Context<'a> = &'a mut Vec<Vec<f64>>;

    fn hash(object: &Thing) -> u64 {
        match object {
            Thing::Box(i) | Thing::Add(i) => *i as u64,
            Thing::Name(name) => name.len() as u64,
        }
    }

    fn index(
        _vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Thing,
        key: &Value<Self>,
    ) -> Result<Value<Self>, Self> {
        let key = key.string().unwrap();
        Ok(match (object, key.as_str()) {
            (Thing::Box(i), "Count") => Value::from(cx[*i].len()),
            (Thing::Box(i), "Add") => Value::Object(Thing::Add(*i)),
            (Thing::Box(_), "Name") => Value::Object(Thing::Name("box")),
            _ => Value::Nil,
        })
    }

    fn set_index(
        _vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Thing,
        _key: &Value<Self>,
        value: Value<Self>,
    ) -> Result<(), Self> {
        if let Thing::Box(i) = object {
            cx[*i] = vec![value.number().unwrap()];
        }
        Ok(())
    }

    fn call(
        _vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Thing,
        args: Values<Self>,
    ) -> Result<Values<Self>, Self> {
        let Thing::Add(i) = object else { panic!() };
        assert_eq!(args.len(), 1, "a method gets no box");
        cx[*i].push(args[0].number().unwrap());
        Ok(Vec::new())
    }

    fn text(_vm: &mut Vm<Self>, _cx: &mut Self::Context<'_>, object: &Thing) -> Str {
        Str::new(&format!("{object:?}"))
    }

    fn equals(
        _vm: &mut Vm<Self>,
        _cx: &mut Self::Context<'_>,
        object: &Thing,
        other: &Value<Self>,
    ) -> bool {
        matches!((object, other), (Thing::Name(a), Value::Str(b)) if *a == b.as_str())
    }

    fn arithmetic(_: Arithmetic, a: &Value<Self>, b: &Value<Self>) -> Option<Value<Self>> {
        match (a, b) {
            (Value::Object(Thing::Box(a)), Value::Object(Thing::Box(b))) => {
                Some(Value::Object(Thing::Box(a + b)))
            }
            _ => None,
        }
    }

    fn items(
        _vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Thing,
    ) -> Option<Values<Self>> {
        match object {
            Thing::Box(i) => Some(cx[*i].iter().map(|v| Value::Number(*v)).collect()),
            _ => None,
        }
    }
}

fn machine() -> Vm<Game> {
    let mut vm = Vm::new();
    let globals = vm.globals();
    vm.set(globals, "box", Value::Object(Thing::Box(0)));
    vm.set_native(
        globals,
        Native {
            name: "twice",
            call: |vm, cx, args| {
                let mut all = vm.call(cx, &args[0], Vec::new())?;
                all.extend(vm.call(cx, &args[0], Vec::new())?);
                Ok(all)
            },
        },
    );
    vm
}

fn run(source: &str) -> std::result::Result<String, String> {
    let mut vm = machine();
    vm.set_most_steps(1_000_000);
    let mut boxes = vec![vec![7.0, 8.0], vec![]];
    let main = vm.load(source, "test").map_err(|e| e.to_string())?;
    let values = { vm.call(&mut &mut boxes, &main, Vec::new()) }.map_err(|e| e.to_string())?;
    let mut texts = Vec::new();
    for value in &values {
        texts.push(vm.text(&mut &mut boxes, value).unwrap().to_string());
    }
    Ok(texts.join(" "))
}

#[track_caller]
fn gives(source: &str, wanted: &str) {
    assert_eq!(run(source).as_deref(), Ok(wanted), "{source}");
}

#[track_caller]
fn fails(source: &str, wanted: &str) {
    let error = run(source).expect_err(source);
    assert!(error.contains(wanted), "{source}\n  gives {error}");
}

#[test]
fn calculations() {
    gives(
        "return 7 % 3, -7 % 3, 7 % -3, 2 ^ 10, -2 ^ 2, 2 ^ -1",
        "1 2 -2 1024 -4 0.5",
    );
    gives("return 0x10, 1e3, .5, 3., 0xA.8p1", "16 1000 0.5 3 21");
    gives(
        "return 10 / 4, '10' * 2, 1 / 0, -1 / 0",
        "2.5 20 Infinity -Infinity",
    );
    gives(
        "return 1e15, 1e14, 0.1 + 0.2, 1e-5, 1e-6",
        "1E+15 100000000000000 0.30000000000000004 0.00001 1E-06",
    );
    gives(
        "return 1 < 2, 2 <= 2, 'a' < 'b', 1 == '1', 1 ~= 2, 3 > 2, 3 >= 4",
        "true true true false true true false",
    );
    gives(
        "return not nil, not 0, nil == false, 1 and 2, nil and 1, false or 3, 1 or 2",
        "true false false 2 nil 3 1",
    );
    gives(
        "return 'a' .. 1 .. 'b' .. 2.5, #'abc', #'ключ'",
        "a1b2.5 3 4",
    );
    fails(
        "return {} + 1",
        "test:1: attempt to perform arithmetic on a table value",
    );
    fails("return 1 < 'a'", "attempt to compare number with string");
    fails("return 'a' .. nil", "attempt to concatenate a nil value");
}

#[test]
fn variables_and_blocks() {
    gives(
        "local a, b, c = 1, 2 do local a = 5 b = a end return a, b, c",
        "1 5 nil",
    );
    gives("local a, b = 1, 2 a, b = b, a return a, b", "2 1");
    gives(
        "local t, i = {}, 1 i, t[i] = 2, 'x' return i, t[1], t[2]",
        "2 x nil",
    );
    gives(
        "x = 3 local function f() return x end x = 4 return f(), _G.x",
        "4 4",
    );
    gives(
        "local a = 1 if a == 2 then return 'x' elseif a == 1 then return 'y' else return 'z' end",
        "y",
    );
    gives(
        "local i = 0 while true do i = i + 1 if i > 4 then break end end return i",
        "5",
    );
    gives(
        "local i = 0 repeat local j = i i = i + 1 until j >= 3 return i",
        "4",
    );
    fails("local x = = 1", "test:1: unexpected symbol near '='");
    fails("\n\nfor", "test:3: name expected");
    fails("break", "no loop to break");
}

#[test]
fn loops() {
    gives(
        "local s = '' for i = 1, 3 do s = s .. i end return s",
        "123",
    );
    gives(
        "local s = '' for i = 3, 1, -1 do s = s .. i end return s",
        "321",
    );
    gives("local s = '' for i = 1, 0 do s = s .. i end return s", "");
    gives(
        "local s = '' for i = 1, 2 do for j = 1, 2 do if j == 2 then break end s = s .. i .. j end end return s",
        "1121",
    );
    gives(
        "local s = '' for i = 1, 5 do if i % 2 == 0 then goto continue end s = s .. i ::continue:: end return s",
        "135",
    );
    gives(
        "local s = '' for i = 1, 3 do local x = i goto next local y = 1 ::next:: s = s .. x end return s",
        "123",
    );
    gives("do goto done end local x = 1 ::done:: return 'ok'", "ok");
    fails("goto nowhere", "no visible label 'nowhere'");
    fails(
        "for i = 'x', 2 do end",
        "'for' initial value must be a number",
    );
    fails("while true do end", "runs for too long");
    fails(
        "local function f() return f() + 1 end return f()",
        "stack overflow",
    );
}

#[test]
fn functions() {
    gives(
        "local function f(a, b, ...) return b, a, ... end return f(1, 2, 3, 4)",
        "2 1 3 4",
    );
    gives(
        "local function f(...) return select('#', ...), ... end return (f(1, nil, nil))",
        "3",
    );
    gives(
        "local function f(...) local t = {...} return #t, (...) end return f(5, 6)",
        "2 5",
    );
    gives(
        "local function f() return 1, 2 end return f(), f()",
        "1 1 2",
    );
    gives(
        "local function f() return 1, 2 end local t = {f(), f()} return #t",
        "3",
    );
    gives(
        "local t = {} function t.a(x) return x end function t:b(x) return self == t, x end return t.a(1), t:b(2)",
        "1 true 2",
    );
    gives("local f = |x, y| x + y return f(1, 2)", "3");
    gives(
        "local function count() local n = 0 return function() n = n + 1 return n end end local a, b = count(), count() a() return a(), b()",
        "2 1",
    );
    gives(
        "local fs = {} for i = 1, 3 do fs[i] = function() i = i + 1 return i end end return fs[1](), fs[1](), fs[2]()",
        "2 3 3",
    );
    gives(
        "local function fac(n) if n < 2 then return 1 end return n * fac(n - 1) end return fac(10)",
        "3628800",
    );
    gives("return ('x'):rep(3), #('abc'):upper()", "xxx 3");
    gives(
        "return type(print), type(type), type{}, type'x'",
        "nil function table string",
    );
    fails(
        "local t = {} t.x.y = 1",
        "attempt to index a nil value (for 'y')",
    );
    fails("local t = {}\nt.f()", "test:2: attempt to call a nil value");
}

#[test]
fn tables_keep_their_order() {
    gives(
        "local t = {z = 1, a = 2, 10, m = 3, 20} local s = '' for k, v in pairs(t) do s = s .. k .. '=' .. v .. ' ' end return s",
        "z=1 a=2 1=10 m=3 2=20 ",
    );
    gives(
        "local t = {b = 1, a = 2} t.b = nil t.c = 3 t.b = 4 local s = '' for k in pairs(t) do s = s .. k end return s",
        "bac",
    );
    gives(
        "local t = {} for i = 1, 100 do t['k' .. i] = i end for i = 1, 99 do t['k' .. i] = nil end t.x = 1 local s = '' for k in pairs(t) do s = s .. k end return s",
        "k100x",
    );
    gives("local t = {1, 2, 3, nil, 5} return #t", "3");
    gives("local t = {} t[3] = 3 t[2] = 2 t[1] = 1 return #t", "3");
    gives(
        "local t = {1, 2, 3} t[#t] = nil t[#t + 1] = 9 return #t, t[3]",
        "3 9",
    );
    gives(
        "local t = {} t[1.0] = 'a' t['1'] = 'b' return t[1], #t",
        "a 1",
    );
    gives(
        "local t = {} for k, v in pairs({a = 1, b = 2, c = 3}) do t[#t + 1] = k end return table.concat(t, ',')",
        "a,b,c",
    );
    gives(
        "local t = {a = 1, b = 2} for k in pairs(t) do t[k] = nil end return next(t)",
        "nil",
    );
    fails("local t = {} t[nil] = 1", "table index is nil");
}

#[test]
fn loops_over_collections() {
    gives(
        "local s = '' for v in {5, 6, x = 7} do s = s .. v end return s",
        "567",
    );
    gives(
        "local s = '' for v in box do s = s .. v end return s, #box",
        "78 2",
    );
    gives(
        "local s = '' for i, v in pairs(box) do s = s .. i .. ':' .. v .. ' ' end return s",
        "1:7 2:8 ",
    );
    gives(
        "local s = '' for i, v in ipairs({4, 5, nil, 6}) do s = s .. i .. v end return s",
        "1425",
    );
    gives(
        "local s = '' for w in string.gmatch('one two', '%a+') do s = s .. '<' .. w .. '>' end return s",
        "<one><two>",
    );
    fails("for x in 5 do end", "attempt to call a number value");
}

#[test]
fn things_of_the_game() {
    gives(
        "box.Add(1) box:Add(2) return box.Count, box.Missing",
        "4 nil",
    );
    gives("box.Anything = 3 return box.Count", "1");
    gives(
        "return box.Name == 'box', box.Name ~= 'box', 'box' == box.Name, box == box, box == 1",
        "true false true true false",
    );
    gives(
        "local t = {} t[box] = 1 return t[box], tostring(box + box)",
        "1 Box(0)",
    );
    gives(
        "return twice(function() box.Add(1) return box.Count end)",
        "3 4",
    );
    fails(
        "return box - 1",
        "attempt to perform arithmetic on a userdata value",
    );
}

#[test]
fn the_engine_knows_who_asks() {
    let mut vm = machine();
    let globals = vm.globals();
    vm.set_native(
        globals,
        Native {
            name: "where",
            call: |vm, _cx, _args| Ok(vec![Value::text(&vm.place().unwrap())]),
        },
    );
    let main = vm.load("local a = 1\nreturn where()", "test").unwrap();
    let values = vm.call(&mut &mut Vec::new(), &main, Vec::new()).unwrap();
    assert_eq!(values, [Value::text("test:2")]);
}

#[test]
fn errors() {
    gives("return pcall(error, 'x')", "false x");
    gives("return pcall(function() error('x') end)", "false test:1: x");
    gives("return pcall(function() error('x', 0) end)", "false x");
    gives(
        "local function f() error('x', 2) end\nreturn pcall(function()\nf() end)",
        "false test:3: x",
    );
    gives("local ok, e = pcall(error, {code = 5}) return e.code", "5");
    gives("return pcall(function(a) return a end, 1)", "true 1");
    gives(
        "return xpcall(function() error('x', 0) end, function(e) return e .. '!' end)",
        "false x!",
    );
    gives(
        "return select(2, pcall(function() local x = nil; return x.y end))",
        "test:1: attempt to index a nil value (for 'y')",
    );
    fails("assert(false, 'no')", "no");
    fails("assert(nil)", "assertion failed!");
}

#[test]
fn metatables() {
    gives(
        "local t = setmetatable({}, {__index = function(t, k) return k .. '!' end}) return t.a, rawget(t, 'a')",
        "a! nil",
    );
    gives(
        "local base = {x = 1} local t = setmetatable({}, {__index = base}) return t.x",
        "1",
    );
    gives(
        "local log = {} local t = setmetatable({}, {__newindex = log}) t.a = 1 return rawget(t, 'a'), log.a",
        "nil 1",
    );
    gives(
        "local m = {__add = function(a, b) return 'sum' end, __eq = function() return true end, __lt = function() return true end, __call = function(self, x) return x end, __tostring = function() return 'T' end, __len = function() return 9 end, __concat = function() return 'cat' end, __unm = function() return 'neg' end} local a, b = setmetatable({}, m), setmetatable({}, m) return a + 1, a == b, a < b, a <= b, a(4), tostring(a), #a, a .. 'x', -a",
        "sum true true false 4 T 9 cat neg",
    );
    gives(
        "local C = {} C.__index = C function C.new(x) return setmetatable({x = x}, C) end function C:get() return self.x end return C.new(7):get()",
        "7",
    );
    gives(
        "local n = 0 setmetatable(_G, {__index = function(t, k) return k end}) return undefined",
        "undefined",
    );
}

#[test]
fn coroutines() {
    gives(
        "local c = coroutine.create(function(a) local b = coroutine.yield(a + 1) return b * 2 end) local _, x = coroutine.resume(c, 1) local s = coroutine.status(c) local _, y = coroutine.resume(c, 5) return x, s, y, coroutine.status(c)",
        "2 suspended 10 dead",
    );
    gives(
        "local s = '' for v in coroutine.wrap(function() for i = 1, 3 do coroutine.yield(i) end end) do s = s .. v end return s",
        "123",
    );
    gives(
        "local c = coroutine.create(function() error('x', 0) end) return coroutine.resume(c)",
        "false x",
    );
    gives(
        "local c = coroutine.create(function() end) coroutine.resume(c) return coroutine.resume(c)",
        "false cannot resume dead coroutine",
    );
    fails("coroutine.yield()", "yield");
}

#[test]
fn strings() {
    gives(
        "return ('hello'):sub(2, 3), ('hello'):sub(-3), ('hello'):sub(2), ('привет'):sub(2, 3)",
        "el llo ello ри",
    );
    gives(
        "return ('hello'):find('l'), ('hello'):find('xyz'), ('a.b'):find('.', 1, true), ('hello'):find('l(.)')",
        "3 nil 2 3 4 l",
    );
    gives(
        "return ('key = value'):match('^(%w+)%s*=%s*(%w+)$')",
        "key value",
    );
    gives("return ('hello world'):gsub('o', '0')", "hell0 w0rld 2");
    gives(
        "return ('hello world'):gsub('(%w+)', '<%1>', 1)",
        "<hello> world 1",
    );
    gives(
        "return ('abc'):gsub('%w', {a = '1', b = true and 2})",
        "12c 3",
    );
    gives("return ('abc'):gsub('', '-')", "-a-b-c- 4");
    gives(
        "return ('abc'):gsub('.', function(c) if c == 'b' then return 'B' end end)",
        "aBc 3",
    );
    gives(
        "return ('f(a(b)c)d'):match('%b()'), ('THE (quick) fox'):find('%((%a+)%)')",
        "(a(b)c) 5 11 quick",
    );
    gives(
        "return ('  x '):match('^%s*(.-)%s*$') .. '|', ('2024-01-02'):match('(%d+)-(%d+)')",
        "x| 2024 01",
    );
    gives(
        "return ('THE END'):gsub('%f[%a]%a+', string.lower)",
        "the end 2",
    );
    gives(
        "return ('x'):byte(), string.char(72, 105), ('abc'):reverse(), ('a,b'):rep(2, ';')",
        "120 Hi cba a,b;a,b",
    );
    gives(
        "return ('abc'):startsWith('ab'), ('abc'):endsWith('x'), ('abc'):contains('b')",
        "true false true",
    );
    gives(
        "return tostring(nil), tonumber('0x1F'), tonumber(' 12 '), tonumber('x'), tonumber('ff', 16), tonumber('8', 8)",
        "nil 31 12 nil 255 nil",
    );
    gives(
        r#"return '\65\x42\u{43}\n' .. [[
x]] .. [==[]]]==]"#,
        "ABC\nx]]",
    );
    fails("return ('a'):rep(1e9)", "too large");
    fails("return ('x'):find('%')", "malformed pattern");
}

#[test]
fn formatted() {
    gives(
        "return string.format('%d %5d|%-5d|%05d %+d', 3, 42, 42, -42, 7)",
        "3    42|42   |-0042 +7",
    );
    gives(
        "return string.format('%.2f %6.1f %g %g %g %e', 1.005, 2.25, 0.1, 1e20, 100000, 12345.678)",
        "1.00    2.2 0.1 1e+20 100000 1.234568e+04",
    );
    gives(
        "return string.format('%s %10s|%-6s|%.2s %q %% %x %X %c', true, 'ab', 'cd', 'xyz', 'a\"b', 255, 255, 65)",
        "true         ab|cd    |xy \"a\\\"b\" % ff FF A",
    );
    fails("return string.format('%d')", "no value");
}

#[test]
fn table_functions() {
    gives(
        "local t = {1, 2, 3} table.insert(t, 4) table.insert(t, 1, 0) local r = table.remove(t, 2) return table.concat(t, ','), r, table.remove(t), #t",
        "0,2,3,4 1 4 3",
    );
    gives(
        "local t = {3, 1, 2} table.sort(t) return table.concat(t)",
        "123",
    );
    gives(
        "local t = {3, 1, 2} table.sort(t, function(a, b) return a > b end) return table.concat(t)",
        "321",
    );
    gives(
        "local t = table.pack(1, nil, 3) return t.n, table.unpack({1, 2, 3}, 2)",
        "3 2 3",
    );
    gives("return unpack({1, 2})", "1 2");
    fails(
        "table.insert(nil, 1)",
        "bad argument #1 to 'insert' (table expected, got nil)",
    );
    fails("table.sort({1, 'x'})", "attempt to compare");
}

#[test]
fn numbers_with_functions() {
    gives(
        "return math.floor(-1.5), math.ceil(1.2), math.max(1, 5, 3), math.min(4, 2), math.abs(-3)",
        "-2 2 5 2 3",
    );
    gives(
        "return math.clamp(5, 1, 3), math.lerp(0, 10, 0.5), math.round(2.55, 1), math.sign(-3), math.remap(5, 0, 10, 0, 1)",
        "3 5 2.6 -1 0.5",
    );
    gives(
        "for i = 1, 1000 do local r = math.random(3, 5) assert(r >= 3 and r <= 5 and r % 1 == 0) assert(math.random() < 1) end math.randomseed(5) local a = math.random() math.randomseed(5) return a == math.random()",
        "true",
    );
    gives(
        "return bit32.band(12, 10), bit32.bor(12, 10), bit32.bxor(12, 10), bit32.lshift(1, 4), bit32.rshift(16, 2), bit32.bnot(0)",
        "8 14 6 16 4 4294967295",
    );
    gives(
        "local t = os.date('*t', 86400 * 365) return t.year, t.month, t.day, os.date('%Y-%m-%d', 951782400), os.time({year = 2000, month = 2, day = 29, hour = 0})",
        "1971 1 1 2000-02-29 951782400",
    );
}

#[test]
fn json() {
    gives(
        r#"local t = json.parse('{"b": [1, 2.5, true, null], "a": {"x": "\\u0041\\n"}, "c": {}}') return t.b[2], #t.b, t.a.x, json.serialize(t)"#,
        "2.5 3 A\n {\"b\":[1,2.5,true],\"a\":{\"x\":\"A\\n\"},\"c\":{}}",
    );
    fails("json.parse('{\"a\" 1}')", "invalid JSON");
    fails("json.parse('[1, 2')", "invalid JSON");
}

#[test]
fn what_is_not_used_goes_away() {
    let mut vm = machine();
    let source = "kept = {} for i = 1, 300000 do local t = {i} t.me = t if i % 100000 == 0 then kept[#kept + 1] = t end end";
    let main = vm.load(source, "test").unwrap();
    let mut boxes = Vec::new();
    let before = vm.size();
    vm.call(&mut &mut boxes, &main, Vec::new()).unwrap();
    assert!(vm.size() < before + 10, "{} left of {before}", vm.size());
    let check = vm
        .load("return kept[3].me == kept[3], kept[3][1]", "test")
        .unwrap();
    let values = vm.call(&mut &mut boxes, &check, Vec::new()).unwrap();
    assert_eq!(values, [Value::Bool(true), Value::Number(300_000.0)]);
}

#[test]
fn values_the_engine_keeps() {
    let mut vm = machine();
    let mut boxes = Vec::new();
    let main = vm
        .load(
            "local n = 0 return function() n = n + 1 return n end",
            "test",
        )
        .unwrap();
    let function = vm
        .call(&mut &mut boxes, &main, Vec::new())
        .unwrap()
        .remove(0);
    let kept = vm.keep(function);
    vm.tidy_up();
    let function = vm.kept(kept);
    vm.call(&mut &mut boxes, &function, Vec::new()).unwrap();
    let values = vm.call(&mut &mut boxes, &function, Vec::new()).unwrap();
    assert_eq!(values, [Value::Number(2.0)]);
    vm.release(kept);
    vm.tidy_up();
    assert!(vm.kept(kept).is_nil());
}
