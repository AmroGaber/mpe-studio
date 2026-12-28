# MPE Studio

Single-file Windows helper for building and testing LogRhythm MPE parsers.

## What it does

- Connects to MS SQL `LogRhythmEMDB` with a SQL username and password, read-only
- Works offline so you can paste or load a few sample logs
- Expands LogRhythm tags such as `<sip>` and tests `.NET`-style named-group regex
- Tests base rules, then sub-rules
- Browses a community catalog of parsers and integration guides
- Submits a local draft as a GitHub pull request under the author's GitHub username
- Never writes to `LogRhythmEMDB`

## Build

```powershell
cargo build --release
```

The executable is `target\release\mpe-studio.exe`.

## Run

1. Start `mpe-studio.exe`.
2. Choose **Connect** and enter the SQL Server, database (`LogRhythmEMDB`), username, and password.
3. Or choose **Offline** to test logs without a database.
4. Use **Community** to download catalog parsers, or **Submit** to open a GitHub pull request.

The Community tab defaults to `AmroGaber/logrhythm-parsers`. Download needs no login. Submit needs a GitHub personal access token with `repo` scope. The token is kept in memory only.

## Catalog layout

```
catalog.json
parsers/<id>/parser.json
parsers/<id>/GUIDE.md
parsers/<id>/samples.log
```
