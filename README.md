# ScriptForge

ScriptForge is a statically typed programming language with Python-style syntax. Indentation defines
blocks, types are declared explicitly in Java style, and the compiler is written in Rust. Web programs
compile to plain HTML, CSS and JavaScript that run in any browser without a runtime.

```sf
from scriptforge.web import *

title:
    "Hello"

button:
    text = "Click me"
    onclick = greet

script:
    def greet():
        print("Hello from ScriptForge!")
```

Source files use the `.sf` extension and the compiler is called `sf`.

**Status:** early development, version 0.2.0. The web target and the language core are usable.
Native executables and a bytecode VM are not implemented yet; see [Project status](#project-status).

## Contents

- [Installation](#installation)
- [Quick start](#quick-start)
- [Language guide](#language-guide)
- [Web target](#web-target)
- [Command line](#command-line)
- [Diagnostics](#diagnostics)
- [Project status](#project-status)
- [Development](#development)

## Installation

Requirements: a stable Rust toolchain, version 1.75 or newer. There are no other dependencies.

```bash
cargo build --release
```

The compiler is written to `target/release/sf` (`sf.exe` on Windows). During development you can run it
through Cargo instead:

```bash
cargo run --bin sf -- run examples/hello_world/main.sf
```

## Quick start

Create `hello.sf`:

```sf
String name = "Metrix"
int age = 31
print("Hello, " + name + "!")
print(age)
```

```bash
$ sf run hello.sf
Hello, Metrix!
31
```

To build a web page, see [Web target](#web-target). More programs are in the `examples/` directory.

## Language guide

### Variables and types

Every variable is declared with its type written before the name. There is no type inference. After
the declaration the type never changes, and assignments do not repeat it.

```sf
int age = 31
age = 32          # fine
age += 1          # compound assignment: += -= *= /= %=
age = "32"        # compile-time error
```

| Type | Description | Literal examples |
|---|---|---|
| `byte` | 8-bit integer | `100` |
| `short` | 16-bit integer | `-300` |
| `int` | 32-bit integer | `31`, `-2147483648` |
| `long` | 64-bit integer | `5000000000L` |
| `float` | 32-bit floating point | `1.5f`, `3e2f` |
| `double` | 64-bit floating point | `179.9`, `1e3` |
| `char` | single character | `'x'`, `'\n'` |
| `boolean` | truth value | `true`, `false` |
| `String` | text | `"text"`, `"tab\there"` |

String and char literals support the escapes `\n \t \r \0 \\ \" \'`. Comments start with `#`.

### Operators

From lowest to highest precedence:

| Operators | Notes |
|---|---|
| `or` | short-circuiting, `boolean` only |
| `and` | short-circuiting, `boolean` only |
| `not` | prefix, `boolean` only |
| `==` `!=` `<` `<=` `>` `>=` | cannot be chained; ordering works on numbers and `char` |
| `+` `-` | `+` also joins two `String` values |
| `*` `/` `%` | |
| `-` (unary) | |

Both operands of a binary operator must have the same type. There are no implicit conversions.

### Control flow

```sf
if score >= 90:
    print("A")
elif score >= 80:
    print("B")
else:
    print("C")

while n > 0:
    n -= 1

for int i in range(0, 10, 2):    # range(start, end[, step]); end is exclusive
    if i == 4:
        continue
    print(i)
```

`for` loops iterate over `range(...)` with an `int` or `long` variable. The bounds are evaluated once,
and assigning to the loop variable does not affect the iteration. `break` and `continue` apply to the
innermost loop. Blocks must start on a new line; one-line blocks are not supported.

### Functions

```sf
def add(int a, int b) -> int:
    return a + b

def greet(String who):            # no "->": returns nothing
    print("Hello, " + who + "!")

greet("Metrix")
print(add(2, 3))
```

- Parameter and return types are explicit. A function without `->` returns nothing.
- Functions are defined at the top level and may be called before their definition. Recursion works.
- A function sees its own parameters and locals plus the module-level variables declared before the
  function in the file. It cannot see the variables of its caller.
- Every path of a function with a return type must end in `return`.

### Conversions

Conversions are explicit and use the type name as a function:

```sf
double d = double(age) / 2.0
int n = int(3.99)           # 3
String s = String(42)
char c = char(65)           # 'A'
```

| From | To | Behavior |
|---|---|---|
| any number | any number | Floating point to integer truncates, saturates at the range limits, and turns NaN into 0. `byte` and `short` are reached through `int`. Integer narrowing wraps. |
| `char` | `byte` `short` `int` `long` | Code point |
| `byte` `short` `int` `long` | `char` | Lower 16 bits as a code point |
| any type | `String` | Text form (`1.0`, `true`) |

Parsing text into numbers is not available yet. As in Java, an `int` constant that fits may be used
directly where a `byte` or `short` is expected (`byte b = 100`).

### Integer arithmetic

Integer arithmetic wraps around on overflow, as in Java (`2147483647 + 1` is `-2147483648`). Integer
division truncates toward zero. Division or remainder by zero is a runtime error for integers; for
floating point it yields `Infinity` or `NaN`.

### Scopes

Each block opens a scope. Declaring a name twice in the same scope is an error; an inner block may
declare a name that exists in an outer block, which shadows it.

### Imports

```sf
from scriptforge import *
from scriptforge.web import *
from scriptforge.web import set_text, alert
```

Only `from module import *` and `from module import name, ...` are supported, and only the modules
`scriptforge` and `scriptforge.web` exist. Aliases (`as`) and `import module` are not supported yet.

## Web target

```bash
sf build page.sf --target web            # writes dist/index.html, style.css, script.js
sf build page.sf --target web --out site # choose the output directory
```

The output is three ordinary files:

```text
dist/
├── index.html
├── style.css
└── script.js
```

A web module starts with `from scriptforge.web import *`. Its top level consists of blocks only; all
code lives in `script:` blocks.

```sf
from scriptforge.web import *

title:
    "ScriptForge Counter"

style:                           # applies to the page body
    background = "#0b0f0e"
    color = "#ffffff"
    font_size = 18               # numbers become px; font_size becomes font-size

heading:
    text = "Counter"
    level = 1

box:                             # container for other elements
    id = "card"
    style:                       # styles for this element only
        padding = 24
    paragraph:
        id = "count"
        text = "Count: 0"
    button:
        text = "Increase"
        onclick = increase
    input:
        id = "name"
        placeholder = "Your name"
        oninput = greet

script:
    int count = 0

    def increase():
        count += 1
        set_text("count", "Count: " + String(count))

    def greet():
        print("Hello, " + get_value("name"))
```

### Blocks

| Block | Properties |
|---|---|
| `title:` | one string literal on the following line |
| `style:` | `name = "value"` or `name = number` |
| `script:` | ScriptForge code; functions defined here can be used as event handlers |
| `heading` | `text`\*, `level` (1 to 6, default 1) |
| `paragraph` | `text`\* |
| `button` | `text`\* |
| `link` | `text`\*, `href`\* |
| `image` | `src`\*, `alt` |
| `input` | `placeholder`, `value`, `type` (`text`, `number`, `password`, `email`), `oninput`, `onchange` |
| `box` | contains other elements |

\* required. Every element also accepts `id`, `onclick` and a nested `style:` block. Only `box` can
contain other elements.

- `text`, `href`, `src`, `id` and similar properties must be string literals, because they produce
  static HTML. Content that changes at runtime is set from a script with `set_text`.
- Event handlers (`onclick = name`) must name a function without parameters that returns nothing. The
  function may be defined before or after the element.
- Style names use `snake_case` and are written as `kebab-case`. Numbers get a `px` unit except for
  `opacity`, `z_index`, `line_height`, `font_weight`, `flex`, `flex_grow`, `flex_shrink`, `order`
  and `zoom`. Values cannot contain `{`, `}`, `;` or line breaks.
- Elements receive an automatic `id` of the form `sf-N` only when they need one (event handlers or
  their own styles). The prefix `sf-` is reserved.
- Text is HTML-escaped.

### Functions for web scripts

Available after importing `scriptforge.web`:

| Function | Description |
|---|---|
| `set_text(String id, String text)` | Sets the text content of an element |
| `get_text(String id) -> String` | Reads the text content of an element |
| `get_value(String id) -> String` | Reads the value of an `input` |
| `alert(String message)` | Shows a browser alert |

`print(...)` writes to the browser console. If the id argument is a string literal, the compiler
checks that an element with that id exists.

### How code maps to JavaScript

The generated JavaScript keeps ScriptForge semantics:

- `int`, `short` and `byte` arithmetic wraps like Java; integer division truncates and throws on zero.
- `long` is a `BigInt` wrapped to 64 bits.
- `float` values pass through `Math.fround`.
- `char` is a one-character string.
- Numbers print in the same format as the interpreter (`1.0`, `Infinity`).
- Names that are reserved in JavaScript, and shadowed variables, are renamed in the output.

Helper functions are emitted only when the program uses them. A program without a web import also
builds: its code becomes `script.js` and the page is empty.

## Command line

| Command | Description |
|---|---|
| `sf check <file.sf>` | Parse and type-check a file |
| `sf run <file.sf>` | Check and run a program with the built-in interpreter |
| `sf build <file.sf> --target web [--out <dir>]` | Generate HTML, CSS and JavaScript (default directory: `dist`) |
| `sf build <file.sf> --target native` | Not implemented yet |
| `sf build <file.sf> --target bytecode` | Not implemented yet |
| `sf --help`, `sf --version` | Usage and version |

Exit codes: `0` success, `1` compile, runtime or I/O error, `2` usage error or unsupported feature.

`sf run` executes programs with a tree-walking interpreter that exists for development and testing. It
is not the planned bytecode VM, and it cannot run web modules; build those with `--target web`.

## Diagnostics

Errors show the file, line and column, the source line and a short explanation:

```text
error: mismatched types: argument 2 of `area` expects `int`, found `String`
 --> shapes.sf:4:15
  |
4 | print(area(3, "4"))
  |               ^^^ expected `int`, found `String`
  = note: there are no implicit conversions yet
```

Type checking always runs before a program is executed or built, so no output is produced for a
program with type errors.

## Project status

| Area | Status |
|---|---|
| Lexer with significant indentation, parser, type checker | Implemented |
| Functions, recursion, conversions, `for` loops, logical operators | Implemented |
| Web target (HTML, CSS, JavaScript) | Implemented |
| Interpreter (`sf run`) | Implemented, for development |
| Bytecode target, `.sfb` files and VM | Planned |
| Native target | Planned (LLVM is a candidate backend) |
| Classes, arrays, lists, maps, exceptions, nullable types, generics | Planned |
| Standard library and real module system | Planned; only `scriptforge` and `scriptforge.web` exist |
| Package management | Planned |

Known limitations:

- `long` to `float` conversion can round differently in generated JavaScript than in the interpreter.
- Strings are compared by UTF-16 code unit in JavaScript and by code point in the interpreter, which
  differs only for characters outside the Basic Multilingual Plane.
- A function that runs before a module-level variable it reads has been initialized fails at runtime.

## Development

```bash
cargo test            # unit and integration tests
cargo fmt --check
```

The test suite covers the lexer, parser, type checker, interpreter, the web generators and the command
line. `tests/web_node.rs` runs programs both in the interpreter and as generated JavaScript in Node.js
and compares their output; those tests are skipped when `node` is not installed.

Source layout:

```text
src/
├── lexer/          tokens, keywords, indentation handling
├── parser/         recursive-descent parser
├── ast/            syntax tree
├── semantic/       scopes and static type checking (web.rs: web block validation)
├── types/          built-in types
├── diagnostics/    source locations and error rendering
├── interpreter/    tree-walking interpreter
├── backend/
│   └── web/        page model, HTML, CSS and JavaScript generators
└── cli.rs          the sf command
examples/           sample programs
tests/              integration tests
```
