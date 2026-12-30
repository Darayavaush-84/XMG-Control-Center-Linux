# Adding a language

The JSON files in this directory supply the desktop interface, Rust messages, tray and KDE indicator. English and Italian use the same format as the other languages. Cargo and CMake discover the catalogs at build time.

1. Use `en.json` as the template for `xx.json`, where `xx` is the lowercase two-letter language code.
2. Set `name` to the language's native name. Set `flag` to the code of an existing SVG in `ui/flags/` or add a standalone SVG. Use `aliases` for alternate codes, avoiding collisions with other languages. Regional variants already fall back to their base code.
3. Translate every value under `messages`. Preserve message IDs, placeholders in braces, required trailing spaces and hardware profile names. Use plain text without HTML. The UI looks up messages through `t`. Only new native Rust messages also need an entry in `src/i18n/messages.rs`.
4. From the repository root, run the focused check and then the full build.

```sh
node --test tests/controls.test.cjs
./install.sh --build
```

The optional `node tests/browser.cjs` check uses Playwright to exercise all available catalogs.

## Language selection

With `system` selected, the app reads the first nonempty variable among `LC_ALL`, `LANGUAGE`, `LC_MESSAGES` and `LANG`, in that order. In a colon-separated list it picks the first available language. The C and POSIX locales and unrecognized preferences fall back to English. The `no` and `nn` aliases select the available Norwegian translation, Bokmål.
