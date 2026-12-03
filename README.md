# ScriptForge

A statically typed, Python-inspired programming language (`.sf`), implemented in Rust.
This repository contains the **first compiler prototype** (Milestones 1 and 2 of
`INSTRUCTIONS.md`, plus basic expressions and control flow from Milestone 3).

ScriptForge is its own language: it does not embed or execute Python.

## Build and use

```bash
cargo build --release          # produces target/release/sf
cargo test

sf check examples/hello_world/main.sf   # parse + type-check
sf run   examples/hello_world/main.sf   # check + run (prototype interpreter)
sf build examples/hello_world/main.sf --target web|native|bytecode
```

Exit codes: `0` success, `1` compile/runtime error, `2` usage error or unsupported feature.

Example error:

```text
error: mismatched types: variable `age` has type `int`, but the value has type `String`
 --> examples/errors/type_mismatch.sf:2:7
  |
2 | age = "32"
  |       ^^^^ expected `int`, found `String`
  = note: a variable's declared type cannot change
  = note: there are no implicit conversions yet
```

## What works today

* Typed declarations: `String name = "Simon"`, `int age = 31` (no type inference)
* Reassignment without a type; type never changes; mismatches are compile-time errors
* Types: `byte short int long float double char boolean String`
* Literals: `31`, `5000000000L`, `1.5f`, `179.9`, `'x'`, `"text"`, `true`, `false`
* Operators: `+ - * / %`, `== != < <= > >=`, unary `-`, parentheses
* `print(expr)`, `if` / `elif` / `else`, `while`, `break`, `continue`
* Significant indentation, comments (`#`), source-aware diagnostics (file, line, column, caret)
* Type checking always runs before anything is executed

## What does NOT exist yet

| Area | Status |
|---|---|
| Web backend (HTML/CSS/JS) | not implemented - `sf build --target web` reports this |
| Native backend (LLVM) | not implemented |
| Bytecode backend, `.sfb`, VM, `sf run main.sfb` | not implemented |
| IR | not implemented |
| Functions, classes, `for`, `return` | reserved words, rejected with a clear error |
| Imports / modules / standard library | not implemented |

`sf run file.sf` uses a **temporary tree-walking interpreter** (`src/interpreter`) so the
first milestone can be executed and tested. It is not the ScriptForge VM.

## Decisions made in this prototype (please confirm)

`SPEC.md` marks these as open or unspecified. The prototype picked the most conservative
option so tests can run; none of them should be considered final.

1. **Indentation:** spaces only; tabs in indentation are an error; any width opens a block
   but all lines of a block must match; one-line blocks (`if x: ...`) are not supported.
2. **No implicit conversions.** `double d = 1` and `long l = 1` are errors; use `1.0` / `1L`.
   Only exception (Java's constant rule): an `int` *constant* fitting the range may
   initialize/assign a `byte` or `short`.
3. **Literal suffixes** `L` (long) and `f` (float), as in Java, so every type has a literal path.
4. **Operators** need two operands of the same type; `+` also concatenates `String + String`.
5. **Overflow:** integer arithmetic wraps (Java semantics); division by zero is a runtime error.
6. **Scopes:** a block opens a new scope; redeclaring in the *same* scope is an error;
   shadowing an outer variable in an inner block is currently allowed.
7. **Declarations require an initializer.**
8. **`char`** is a Unicode scalar value in the prototype (Java uses 16-bit units).
9. **Float printing** follows Java style (`1.0`, `Infinity`), not exact Java algorithms.
10. **No `and`/`or`/`not`/`!`** yet: the spelling of logical operators is not decided.
11. **CLI:** `sf build` needs an explicit `--target`; `sf check` is an addition to the proposed CLI.

## Layout

```text
src/lexer/        tokens, keywords (single list), indentation handling
src/parser/       recursive-descent parser (grammar in module docs)
src/ast/          AST
src/semantic/     scopes + static type checking
src/types/        built-in types
src/diagnostics/  spans and error rendering
src/interpreter/  temporary executor (not the VM)
src/backend/      target names; backends not implemented
src/cli.rs        sf command
examples/         hello_world, types, errors
tests/            typesystem, execution, syntax, cli (integration tests)
```

The `ir/`, `imports/`, `vm/` modules and `stdlib/` from the suggested layout are intentionally
not created yet. The spec's `examples/web` is also missing because the web DSL is not specified.
