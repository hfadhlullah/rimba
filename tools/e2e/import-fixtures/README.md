The import checks (`g30-import.mjs`) build their Chrome `Bookmarks` JSON and Firefox
`places.sqlite` fixtures at run time under `target/e2e-tmp` and point `RIMBA_IMPORT_HOME` at them,
so no binary fixture is committed and the real browser profiles are never read.
`shots-settings.mjs` reuses the same builders.
