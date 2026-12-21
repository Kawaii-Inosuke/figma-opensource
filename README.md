# Lumen

A desktop design app for a team. It runs on Windows, Mac (Apple Silicon) and Linux.

## What it does

- **Design files sorted by brand.** Each file belongs to a brand. Brand names ignore capital letters, so "aptiva" and "APTIVA" are the same brand. The brand list checks for new brands every 5 minutes.
- **Shared team storage.** Files are kept in a private GitHub repo, `Kawaii-Inosuke/lumen-files`, as `Brand/Name.lumen` on `main`. Each saved version is a commit.
- **No saving by hand.** An open file is uploaded about every 10 seconds to a temporary branch, `lumen-live/…`. A version goes to `main` every 10 minutes and when the file is closed. When Lumen closes, it waits for the last upload to finish.
- **Working together.** When someone opens a file another person already has open, they join that person's session and both see each other's changes live. The session runs through a free Cloudflare quick tunnel, which Lumen opens and closes by itself. If the first person closes the file, the next person takes over the session.
- **Team password.** Each download includes the team code locked with a team password, so the download alone opens nothing. The first time Lumen runs, it asks for the person's name and the team password. After that it remembers both.
- **Updates.** Lumen checks this repo's latest Release when it starts and every 6 hours. When a newer version is out, it asks **Update now** or **Later**. Update now downloads the new version, waits for uploads to finish, swaps the app and reopens it. Later asks again at the next start.
- **Claude can design in it.** In the AI chat panel's settings, **Connect** on the Claude Desktop card links the two. Claude can then make and edit designs in the open file. Each Claude turn is one undo step.
- **Version number.** **About** shows the app's version, which comes from the release tag.

---

## Maintaining it

### Making a new version

Builds run on GitHub Actions (`.github/workflows/build-lumen.yml`):

```
git tag v1.1
git push origin v1.1
```

That command does three things:
- Builds Windows, Mac and Linux.
- Publishes a Release with `Lumen-windows.zip`, `Lumen-mac.zip` and `Lumen-linux.tar.gz`.
- Builds the tag in as the app's version.

Lumen apps that are already running offer the update within 6 hours, or the next time they start.

For a test build without a Release, use **Actions → Build Lumen → Run workflow**. Those downloads are kept for 7 days. Builds never run on an ordinary push.

### The team code and password

- The build needs one secret, `TEAM_LOCK`. Its value is the locked team code, which starts with `LUMEN2-`.
  - To make it, go to **Preferences → Cloud files → Lock the team code with a team password**.
  - The build refuses any value that isn't a locked code, so an unlocked code can never go into a public download.
- To change the password or the GitHub token, make a new locked code, replace `TEAM_LOCK`, and tag a new version. Everyone is asked for the password again after they update.
- The team password itself is never stored on GitHub. Share it with the team directly.
- The files repo has some temporary branches named `lumen-live/…`. **Never merge them**, even if GitHub offers "Compare & pull request".

### Building on your own computer

Put this repo and `craft-libs` (public, `storytold/craft-libs`) side by side in one folder, then run:

```
cargo build --release -p lumen
```

The app is `target/release/lumen.exe`, or `lumen` on Mac and Linux. To connect it to the team's files, put a `team.key` file next to it that holds the team code.

The GitHub build checks out `craft-libs` at a fixed commit. If you update your local copy, change the `ref:` in the build file to match.

### Never commit

- `team.key`, or the GitHub token.
- Anything this check finds. It must print nothing before each commit:

```
git grep --cached -l -E "github_pa[t]_|gh[p]_[A-Za-z0-9]{20}|LUMEN[12]-[A-Za-z0-9_-]{40}|AI[z]a[0-9A-Za-z_-]{30}|sk-an[t]-"
```

### What's in the repo

| Folder | What it is |
|---|---|
| `apps/lumen` | The desktop app |
| `crates/` | The app's parts. Cloud files and live work are in `crates/ui-egui/src/cloud*` |
| `canvas-mcp/` | Lets Claude Desktop design in the app |
| `brand-agents/` | Turns a brand's material into a `DESIGN.md` the designs follow |
| `design-copilot/` | Scripts that check designs against the brand |
| `.github/workflows/` | The build |
