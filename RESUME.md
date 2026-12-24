# Resume: design app + Claude MCP

**2026-12-18: done on Windows.** The app is built at `figma-opensource/target/release/lumen.exe` (152 MB, self-contained). The live MCP test passes: it opens a file, installs FCC, places two designs side by side and edits one. The status list below is from the pause and is kept for the Linux steps.

## 1.2 IN PROGRESS 2026-12-22 (not committed): designers build websites from pages
Agreed with the user (final, after changes):
- Designer marks pages (frames) Ready for development (canvas right-click, or Home → Cloud files right-click; Ctrl/Shift+click picks several files). Lumen never marks pages built: no "built"/approved status (user's decision, step 4 dropped; no canvas-mcp tools).
- Right-click → Build website…: the FIRST time for a design file Lumen asks for a folder (remembered per file in `<settings>/websites.json`, keyed `cloud:<path>` / `file:<path>` / `name:<name>`); never asked again for that file.
- The folder (`devbuild::sync`): `<File>.lumen` copy, `BUILD.md`, `prototype.json` (every interaction; BUILD.md lists them in plain sentences), `design/<page>/` (desktop|design.png, mobile/tablet.png when drawn, design-context.json, reference.html, check-sizes.html), `assets/<page>/`, `site/` (AI writes `site/<page>.html`, index.html; Lumen never touches it). Updated automatically 4 s after the designer pauses (at most every 10 s): `devbuild::tick`, state `Cloud.dev_sync`.
- Lumen copies `devbuild::PROMPT` and opens the Claude desktop app (`claude://code/new?folder=…`); the window tells the designer: Code tab → choose this folder → paste → write which pages and how they connect, by frame names. Without the app: "open your AI app…". Buttons: Open Claude, Open the folder, Copy the instructions again, Done.
- Right-click a page whose `site/<page>.html` exists → Website ▸ Open website / Check phone, tablet and desktop.
- Every cloud file is also kept on the laptop: `<settings>/local-copies/<brand>/<name>.lumen`, one copy replaced on each quick save/version (`cloud::keep_copy`, in the worker).
- Tests pass: `devbuild::tests::*`, `cloud::tests::*`, `context_menu_tests::the_context_menu_marks_pages_ready_for_development`. Failing BEFORE this work (not ours): `variants_discovery_tests::the_context_menu_lists_combine_for_two_selected_components`, PhotoCraft tests in `vectorize_menu_tests`.
- User's laptop: Claude desktop app installed as a package (HKCR\claude exists; detection works). Still to confirm: what the claude://code/new link does in their app version.
- Mac/Linux paths: read only. Mac: /Applications/<App>.app + `open -a` (editors with the folder). Linux: editor commands on PATH; no Claude/Codex desktop → "open your AI app".
- LATER CHANGES (same day): the pop-up offers every AI app found (`devbuild::AiApp`: Claude, Codex via their links; Cursor, VS Code, Windsurf, Antigravity started with the folder open; Windows finds them via `HKCR\<scheme>`); last used app first (`websites.json` "lastApp"); steps change per app. check-sizes.html is now one view with a Phone | Tablet | Desktop switch. BUILD.md tells the AI to compare with the pictures if it can't open the check page.
- USER TESTED OK (2026-12-22): mark ready, Build website + folder once, all 6 apps open (Claude opens on its normal screen: the link's folder isn't used, the steps cover it), Codex built "Post 0: Series Intro Post" from BUILD.md, Open website, the switch.

### 2026-12-24: 1.1 RELEASED (tag v1.1; Mac needed re-runs, GitHub macOS arm64 capacity). User tests of 1.2 all OK: folder updates, Mark ready from Home, local copies (automatic every 30 s, no Ctrl+S).
### ADDED 2026-12-24 (1.2, not committed): copy between Lumens keeps exact layers
- Cause found: Claude's designs had real text; copying into another Lumen (other window / after restart) pasted the SVG mirror with text outlined → "Group/Vector".
- Fix: `crates/engine/src/cmd/edit/own_clipboard.rs` (+ `own_clipboard_tests.rs`): Copy also writes clipboard HTML with the source file as a `.lumen` archive (images trimmed to copied layers + components) and root ids/tag; new command `edit.pasteLumenLayers`. `Services::clipboard_set_html` (arboard `set().html`), `FigApp::clipboard_set_html`, `ui.last_own_tag`; `menus.rs` copy, `menus/clipboard.rs` paste (own copy still in engine clipboard → normal paste). Ctrl+C SVG mirror now keeps live text (`svg_with_text`); "Copy as SVG" still outlines.
- User tested: copy/paste between Lumens exact.
### 2026-12-24 evening: 1.2 RELEASED. Built for 1.3 (not committed yet when written):
- Update fix: installed 1.1's "Update now" closed and reopened still 1.1 (installer works alone; run by hand it updated D:\Apps\Lumen\Lumen to 1.2). Cause not captured (no log). Fix: `lumen.iss` CloseApplications=force, SetupLogging=yes, PrepareToInstall waits for processes from {app} (kills cloudflared); `lumen_update.rs` waiter waits the same, 3 tries with /LOG `.lumen-update.log`, writes `.lumen-update-result.txt`; next start shows Failed once if code != 0. Verify on the real 1.2 -> 1.3 update.
- Option A: `crates/ui-egui/src/account.rs` initials badge left of the bell (tabs.rs): name field, About Lumen + version, Preferences. User tested OK.
- Window gap at left/top seen once on the 1.3 test copy; gone after re-maximizing; not reproduced (window measured 0,0,1920,1020). Watch for it.
### 1.3 RELEASED; its update still failed. REAL CAUSE (from %TEMP%\Setup Log): updater passed /DIR="\\?\D:\Apps\Lumen\Lumen" (canonicalize long form); Inno refuses "?" and aborts. Fix for 1.4: `lumen.iss` PlainDir() strips \\?\ / \\?\UNC\ in InitializeWizard + CurPageChanged(wpSelectDir) (so 1.1-1.3 updaters work); `lumen_update.rs` plain_path() in target(). Tested: test-AppId installer with /DIR="\\?\..." installed OK. Side effect fixed: uninstalling that test removed the real Lumen.lnk shortcuts; recreated. User's install kept on 1.2 to test 1.2 -> 1.4 for real.
### 1.4 RELEASED: real 1.2 -> 1.4 update WORKED (log: Installation process succeeded, reopened as 1.4) but took ~90 s: PrepareToInstall waited a full minute for the installer itself (it runs from {app}\.lumen-update). 1.5: iss + waiter skip `.lumen-update\`; waiter shows a WinForms "Updating Lumen to X… It opens again by itself in a moment." window (`waiter_script()`, ignored Windows test `the_waiter_runs_the_installer_and_writes_its_result`, run with --include-ignored). Tested: installer from its update folder with \\?\ dir: 14 s.
- Window gap FOUND + FIXED (1.5): a window that STARTS maximized drew its picture 8 px right/down with the restored edge line (PrintWindow showed it; window rect itself was right). External SWP_FRAMECHANGED fixed it, so `apps/lumen/src/window_frame.rs` fit_maximized now adds SWP::FRAMECHANGED. Verified: 3 fresh starts, no gap.
### NEXT
1. 1.2 pre-push checks (CLAUDE.md rule 4): read Mac/Linux paths in devbuild.rs and the clipboard HTML path (arboard on mac/linux), re-read build-lumen.yml, secret check, README section for websites, release build with LUMEN_RELEASE=1.2, About shows 1.2. Then give commit commands (user runs them; no Claude co-author).
2. If Mac runner capacity keeps cancelling: option B (Intel runner cross-compiling arm64) needs user go-ahead.
3. After every build, delete old build leftovers (memory: delete-old-builds). User to delete `.build-tmp\ci-check` (blocked for me).

## BUILT 2026-12-22 (not committed): images in Backblaze B2, the rest on GitHub
- Code: `crates/ui-egui/src/cloud/b2.rs` (S3 SigV4 client, retries, size-based timeouts) and `cloud/store.rs`. `pack`: every `images/<key>` goes to B2 `images/<sha256>`; the file without images, plus `cloud-images.json` (`{images:[{n,h,s}]}`), goes to GitHub. A design part over 40 MB goes to B2 `files/<sha256>.lumen`, with a JSON pointer `{"lumen-cloud":1,…}` on GitHub. `unpack` reverses it; images are cached in `<settings>/cloud-images`, trimmed to 2 GB. The team code `LUMEN1` JSON gains `"s":{e,b,i,k}` (`TeamCode`). Without `s`, files go whole to GitHub as before.
- Also changed: a red/grey save banner on the canvas (`cloud::save_banner`); GitHub requests get a size-based timeout; big files are paced (`pace_until`). `strokeWidth` is accepted as `strokeWeight` (engine `props.rs`). canvas-mcp `server.js` now tells Claude to use strokeWeight.
- Tested: unit tests, a real bucket round trip (`LUMEN_B2_KEYS=… cargo test --release -p lumen-ui-egui --lib -- --include-ignored cloud::`), and user tests: photos and SVG images to B2, reopen, version save on tab close. The 241 MB file: 189 MB of images uploaded, then its 39 MB design part hit the old 60 s GitHub timeout (fixed after). The user skipped re-testing it.
- `target/release/team.key` now holds the plain code with the B2 key (backup: `team.key.github-only`, gitignored). **Before tagging:** the user makes a new locked code (Preferences → Cloud files → Lock) from a Lumen running with that key, and replaces the `TEAM_LOCK` secret. Otherwise releases have no B2.
- Leftovers in the bucket (the key can't delete; delete them on the website if wanted): `_test/*`, 2 `files/*` from tests, and the big test's images (~190 MB).

## (earlier) UPDATE 2026-12-22: storage is Backblaze B2, NOT R2 (the user wants no card)
- **Decided:** Backblaze B2 free tier (10 GB, no card; over the limit it stops, never bills). R2 was dropped because it needs a card. ngrok was dropped (free: 1 endpoint, 1 GB/month). **Keep the free Cloudflare quick tunnel** for live sessions. The user hasn't tried it yet: no known problem. Test live editing on cloud files together before planning any reconnect work.
- **Set up:** B2 account (work email, 2FA on, region EU Central). Bucket `lumen-files` (Private, encryption on, Keep all versions). Endpoint `s3.eu-central-003.backblazeb2.com`. Key `lumen-app` for that bucket only: listBuckets,readBuckets,listFiles,readFiles,writeFiles,readBucketEncryption (**no delete**). Saved in `D:\91Ninjas work projects\design system\lumen-b2-keys.txt` (endpoint/bucket/key_id/application_key). Never print it. The master key is not saved anywhere. Tool: `.toolchain/b2/b2.exe` v5.0.4.
- **Tested with the key:** upload, download and versions work; delete is refused (403); an S3 plain DELETE only adds a *hide* marker, so the data stays. **Conditional writes (If-Match/If-None-Match) return 501 Not Implemented.** So the design must be: GitHub keeps the small, safe-write things (list, claims/notes with the live URL, version index, quick-save pointers); B2 keeps the design data and images stored under content-hash names (never overwritten). Leftover test files: `_test/a.txt` and `_test/b.txt` (bytes; deletable only from the website).
- **Open questions for the design:** whether Lumen encrypts files with the team password before upload (not answered); moving existing files; visible errors; size-based upload timeout; the 64 MB collab limit; the B2 key inside the locked `LUMEN2-` team code.
- **Installer work (2026-12-22):** Inno Setup installer `packaging/windows/lumen.iss`, the updater on `Lumen-Setup.exe`, a Mac .dmg, a Linux AppImage, and workflow changes. The user tested the Windows installer: About showed 1.1, and the desktop icon worked. Not committed. The README is not yet updated for the installers. Mac/Linux steps are unverified (needs a GitHub test run).

## (older) NEXT (decided 2026-12-21): move cloud file storage from GitHub to Cloudflare R2. Plan it with the user on 2026-12-22, then build only after their go-ahead
- **Why:** a brand file imported from a ~100 MB Figma `.fig` became **241 MB** as `.lumen`, almost all of it photos. GitHub refuses single files over 100 MB, so it never uploaded. Today that failure is silent: the last cloud save was 15:50 UTC, and the file only exists in `%APPDATA%\Lumen\Recovery`. Every version is also a full copy, so 5 GB of GitHub storage would fill within days.
- **User's decision:** skip GitHub for files and use **Cloudflare R2, 10 GB free**. Not started; plan it tomorrow.
- **To discuss tomorrow (the options were not chosen yet):**
  1. Designers must stay zero-setup. The R2 keys travel inside the team code (locked `LUMEN2-`, as now). Who creates the R2 account? The user, once. Does R2 need a card for the free tier?
  2. Store photos once by content hash (`images/<hash>`), separate from the design (layers only, a few MB). Versions then upload only the new photos plus the small design. Pairs well with R2.
  3. What replaces GitHub's other jobs: the brand/file list, live-branch claims and heartbeat (who is hosting), and version history. R2 is plain object storage (S3 API) with no commits or atomic refs. Conditional writes (If-Match/If-None-Match) can do the claim.
  4. Moving existing files over from `lumen-files`.
  5. An upload failure must be shown to the designer (it is silent now).
- Free R2 tier figures to re-check tomorrow: 10 GB storage, 1M writes/month, 10M reads/month, no egress fees.
- Also found 2026-12-21: `2025.svg` (64.8 MB) is refused by the SVG importer's 64 MiB limit, with no clear message to the user. `2026.svg` (48 MB) imports in 1.6 s at 0.3 GB and draws in 0.5 s (tested with `.build-tmp/svgprobe`). The ~5 min freeze plus memory climb happened after importing an SVG into a **cloud** file; its cause was not found yet. A `.fig` import of the same brand worked, with a 2–3 s pause.
- **SVG limit raised to 160 MB, NOT COMMITTED YET (2026-12-21 night, user approved).**
  - Code: `crates/svg/src/import.rs` gains `MAX_SVG_BYTES = 160 << 20`, used by `import_svg_with_notes`. Over the limit, the person gets a clear message ("this SVG is N MB, and Lumen opens SVGs up to 160 MB. Export the frames as separate SVGs, or… Save local copy (.fig)").
  - Checked: `cargo test -p lumen-svg` passes (137). With the probe, 2025.svg imports in 11.6 s at 0.5 GB, and a 170 MB SVG gives the message. The release build as `LUMEN_RELEASE=1.1` is OK (in `target/release`).
  - **Open:** one crash (0xc0000409, fast-fail code 7, i.e. a Rust abort; probably a stack overflow) while zooming out on 2025.svg in the 1.1 test copy. It was not reproduced on the second try (stderr captured: empty, no crash). Decide with the user whether to push v1.1 now or investigate first. Then: secret check, commit, tag v1.1.
  - The collab live-session messages are also capped at 64 MB (`crates/collab/src/lib.rs` `max_message_bytes`). Joining a huge file live may fail: handle this in the R2 work.
- **Cloud upload timeout:** `cloud/github.rs` has a 60 s global timeout. A 40 MB file (2026.svg imported) at ~0.2 MB/s upload never finishes, so it retries forever, and only a short toast "Not saved to the cloud yet" shows. Fix in the R2 work: a size-based timeout, small design + separate photos, and a persistent "not in the cloud" mark.
- **Test leftovers to clean up (ask the user first):**
  - In `lumen-files`: `Test Brand/svg test.lumen` and its live branch `lumen-live/7b0342732cc9c2a8`, plus the old stale `lumen-live/6f2c2b752e912472`.
  - Locally: `.build-tmp/svgtest2` (test copy and its config), `.build-tmp/svgprobe` + `svgprobe-target`, `.build-tmp/svgtest`, `.lumen-test`, `.build-tmp/locktest`, `lockgen`, `lockgen-target`.
- The user's installed Lumen is at `D:\Apps\Lumen` (v1.0 from Releases).
- `lumen-cli` doesn't build on its own: craft-control's `agents` feature is off, and clap is missing its `env` feature. Upstream gaps, not fixed.

## CURRENT WORK QUEUE (2026-12-18). If the user says "continue", resume at the first unchecked item
User's request, in order:
1. [x] **One project. Done 2026-12-18 17:10.** Copied both folders in. Verified: the MCP smoke test passes, the exe and toolchain are found, uv sync is done, the Claude config is repointed (backup `claude_desktop_config.json.bak-move`), and `.gitignore` is extended.
   - [ ] LEFT: delete the OLD `design system/canvas-mcp` and `design system/brand-agents`. They were locked: Claude Desktop's MCP server runs from the old path, and the Ollama server's cwd is old brand-agents. Delete after the user restarts Claude Desktop and Ollama is restarted with a cwd outside them. Do NOT edit the old copies.
   - Original plan: Move `canvas-mcp/` (which includes FCC) and `brand-agents/` INTO `figma-opensource/`.
   - Fix the paths: app.js exe lookup, brand-analysis.js toolchain lookup, and the Claude Desktop config → `figma-opensource/canvas-mcp/src/server.js`.
   - Recreate the brand-agents `.venv` with `uv sync`.
   - **NO git commits**: the user commits everything themselves. `craft-libs/`, `.toolchain/` and `.build-tmp/` stay where they are (machine tooling and dependencies).
   - After the move, this file lives at `figma-opensource/RESUME.md`.
2. [x] **design-copilot Python package BUILT and TESTED** (17:50). `uv run python tests/test_copilot.py` passes: brand, planner, observer (on a real app tree, `tests/fixture-tree.json`), grading, icons, images. Modules:
   - `brand`, `color`, `net`
   - `images` (Openverse/Wikimedia keyless; Pexels/Unsplash/Pixabay if keys)
   - `icons` (Iconify), `grade` (mono/wash/duotone/multiply editable + gradient baked)
   - `planner`, `observer`, `server` (JSON-lines worker: `design-copilot serve`)
   - Original spec: **Second agent system, `figma-opensource/design-copilot/`.** Python with NO LLM or API key; plain script agents. It guides and observes the LLM (Claude/OpenAI) while it designs through the MCP:
   - planner: brief → format/canvas, family, styles, checklist, asset queries
   - image agent: free sources, keyless by default
     - images: Openverse (CC) and Wikimedia Commons; optional Pexels/Unsplash/Pixabay if their free keys are set
   - icon agent: Iconify (no key; Lucide/Tabler/Phosphor/…), recoloured to the brand
   - colour-grade agent: brand duotone/tint, both baked into the PNG and as an editable app recipe
     - the user's Figma method, in the app: a layer filled with the brand colour, the image added on top via `image.place {target}`, then `fill.set {index, blend}` + `image.adjust {filters}`
   - observer/reviewer: after create_design/edit_design, checks the node tree against DESIGN.md and critic rules (palette, fonts, sizes, margins, contrast, logo, canvas) and returns fixes as engine commands
   - Separate venv/project from brand-agents. The MCP talks to it over a persistent JSON-lines worker.
3. [x] **Done and live-tested** (`node canvas-mcp/test/copilot-live.js` ALL PASSED: the observer found 8 issues and the score went from 37 to 89 after the fix; editable mono grade; icon recoloured). Open items: `design-copilot/README.md` is not written yet, and the old `design system/canvas-mcp` can be deleted once Claude Desktop restarts (the old node process holds a lock on it). MCP tools for (2): `plan_design`, `find_images`, `find_icons`, `place_image` (download + grade + insert), `place_icon`, `review_design`. Auto-review is appended to the create_design/edit_design results.
4. [x] **NEW DIRECTION (user, 2026-12-19):**
   - Design guides are written by Claude Opus (by hand, like `brand-agents/reference/aptiva-by-claude/`).
   - Cheaper and free-tier models (Sonnet etc.) are then used to TEST whether designs come out right with that guide.
   - The local model and Ollama are DELETED (about 6 GB).
   **Done on 12-19:**
   - Aptiva is installed at `canvas-mcp/design-systems/aptiva/`: Claude's guide, critic rules, Poppins fonts (OFL), logo SVGs taken as vectors from the PDFs (`assets/logo-on-light.svg` and `logo-on-dark.svg`), and 15 past designs covering 8 families. Type sizes are for the 1080 canvas.
   - Asset step: `fetch_assets` (design-copilot `assets.py` + MCP tool). The LLM decides its image and icon needs; the agents fetch, grade and recolour them in parallel and return refs plus a contact sheet image. `place_image {ref}`, `place_icon {ref}` and the new `place_logo` use them.
   - The instructions and `plan_design` now say: plan, then fetch_assets, then draw.
   - Observer: new text-overlap check (with fix), and uppercase styles such as eyebrows no longer flagged.
   - `node canvas-mcp/test/assets-live.js`: ALL PASSED.
   **First Sonnet (free tier) test, 2026-12-19, and the fixes it led to:**
   - Claude Desktop first sent the request to its built-in Claude Design. The MCP instructions and list_design_systems now say to use this app for client brands.
   - Many calls failed:
     - `inspect` returned layer objects that were mistaken for MCP content parts (the `isPart` fix).
     - The gradient format was undocumented, so Sonnet guessed Figma's (angle, gradientTransform), then faked the gradient with 30 bands. Now `fixPaints` converts GRADIENT_LINEAR, gradientStops and angle, and moves paint objects from `fill` into `fills: [...]` (`props.fill` takes colours only). There is a paint help message on errors.
     - The edit_design description listed a non-existent `node.delete`; the real command is `edit.delete`.
   - CONTENT RULE (user): the copy is pre-approved, so it goes on word for word with nothing added. This is in the instructions; plan_design and review_design take `copy`, and the observer's `_check_copy` flags any word not in the copy or in DESIGN.md `fixed_text`, and approved text that is missing.
   - Observer:
     - banding check (one gradient fix);
     - overlap fix pushes down only the layers that collide;
     - per-rule score cap of 30.
   - Aptiva critic rules A16-A21: orange stepper outlines, bright-blue inactive chips, an all-white campaign headline, one text layer per headline, one gradient fill, and no invented model names.
   **Second Sonnet test (6-slide Aptiva carousel vs the designer's PDF), 2026-12-19:**
   - User: close overall and mostly followed the copy. Problems: on slide 3 it invented a "Risk grade 1-7" row and an "Approved (grades 1 to 4)" caption, the latter running past the card edge; "Every model on record. Every model checked." wrapped to 3 lines.
   - The Aptiva guide now has the EXACT campaign grid, measured from the designer's PDF:
     - logo top-left at 54,53, 49px; margin 54; record bar 976x100 with stage-NAME chips #0C77D6 / #FF9700;
     - kicker uppercase and tracked; 76px SemiBold headlines, two-tone #163D70 + #006ECF;
     - cards #E2EDFB with a #3D8EE9 border; stepper navy with an orange ring; footer layout;
     - light glow backgrounds and a diagonal dark gradient. New colours and campaign text styles; critic rules A22-A27.
     - The 6 designer slides are in past/ as campaign-2026-*.png.
   - New observer checks:
     - phrase check (copy words in a new order or context);
     - repeated-label check ("Risk grade" cut from the rule);
     - edges (text past or near a card edge);
     - wrap (box narrower than the content width; sentences split across lines, with a fix that breaks one sentence per line).
   - New MCP tool get_design_system_example (it was referenced but missing).
   - Instructions: copy-table rules (Element = which text, not where; Visual = description, only quoted words are text; never mock up missing screenshots: use a PLACEHOLDER frame); textCase upper and text.style ranges for styling; one-layer headlines at full width.
   **App feature: Combine into one PDF (2026-12-19).**
   - Export section: when 2 or more frames are selected, a "Combine N frames into one PDF…" button opens a dialog (`crates/ui-egui/src/dialogs/combine_pdf.rs`).
   - The dialog shows page thumbnails in reading order. Drag a thumbnail to reorder it, × leaves a page out. It has a file-name field and a "Save in" folder (default Documents, then the last folder used); the browser downloads instead.
   - Engine: `file.exportFramesPdf` takes `ids` and writes those pages in that order. Checked live (reversed order, page sizes correct). The engine's `--lib` tests don't compile here (an older craft_control, unrelated).
   **One permission (2026-12-19):** the MCP now shows ONE tool, `design {action, args}`, by default (all 28 former tools are its actions), so Claude Desktop asks once.
   - Each action's args are still validated, and an error lists the correct args. The instructions get a note on top saying the tool names are actions.
   - `DESIGN_CANVAS_TOOLS=all` brings back one tool per action. All live tests pass in both modes; the tests route calls through `design` when it's the only tool.
   **App cleanup (2026-12-19).**
   - Plugins are off (`menus::PLUGINS_RUN = false`; the palette tab, menu, rail and dev-mode section are hidden).
   - The Agent panel has a "Claude Desktop" card (`ui-egui/src/claude_desktop.rs`): it shows the status, and Connect writes design-canvas into `claude_desktop_config.json` after making a `.bak` copy.
   - About is a single page from `ui-egui/src/app_info.rs` (NAME, ABOUT), with no contributors, models or maker.
   - App renamed **Lumen** (user's choice): window title (`channel::display_name`), build.rs file info, dialogs, and the tr() UI strings. Internal ids and folders stay "Lumen"/"lumen" (settings dirs, eframe storage key, exe name, AppInfo id) so existing data keeps working.
   - Logo: the user is generating one from a prompt; then put it in the app icon, window icon and About mark (About currently draws the letter "L" on the accent colour).
   **Open:**
   - DECIDED (user): brand practice beats the 4.5:1 contrast rule. DESIGN.md `accepted_contrast: [{text, bg}]` (palette names or hex) lists pairs the brand uses on purpose; the observer reports them as info, not error. brand-agents writes this list itself from each family's measured background vs text/accent colours (pairs below 4.5:1). Aptiva: accent on primary, accent on link-blue, accent-yellow on primary. (The key is `bg`, not `on`: YAML reads `on` as true.)
   - Keyless photo sources are weak for corporate stock; ask the user for a free Pexels or Unsplash key.
   - Next: the user tests Aptiva designs through Claude Desktop (restart it to load the new tools).
   - DONE 2026-12-21, RENAMED TO LUMEN EVERYWHERE (user: "remove all the frameforge"): every crate, folder, file name, env var (`LUMEN_*`), extension (`.lumen`), protocol (`lumen://`), app id; the program is `lumen.exe` / `lumen` / `Lumen.app` (`cargo build --release -p lumen`). No `.frameforge` compatibility (none existed). Release version env is `LUMEN_RELEASE` (the old `FRAMEFORGE_VERSION` became `LUMEN_VERSION`, a different thing). Team code file is `team.key` (plain `LUMEN1-` locally; public downloads carry the `LUMEN2-` code locked with the team password, from the `TEAM_LOCK` secret; first open asks name + password; `cloud/lock.rs` = PBKDF2-SHA256 600k + AES-256-GCM via ring). Settings folder moved to `%APPDATA%\Lumen`. No outside sharing server: `DEFAULT_SERVER` is empty (was collab.craftapps.dev) and the Preferences row is gone. About shows the release version. Backup of the source before the rename: `../.build-tmp/before-rename-20261221-1939.tgz`.
   - DONE 2026-12-21, NO-SETUP + GITHUB BUILD. Designers do nothing: `team.key` (team code = repo + token, `LUMEN1-…`) ships beside the exe and overrides the config; first run asks only the name. Every new file (Ctrl+N, `file.new` without name) opens the brand + name dialog: brand dropdown of every brand in the repo + "＋ New brand…", brand/file names matched case-insensitively (aptiva → existing APTIVA folder). File list refreshes at startup, when the dialog opens, and every 5 min. Home sidebar is only Recents + Cloud files (Online, Templates, Join with a code, first-run templates removed). CI: `.github/workflows/build-lumen.yml` builds Windows/Linux/Mac (Apple Silicon) on "Run workflow" or a `v*` tag (not every push); checks out `storytold/craft-libs` at d45308b704 beside the app (the workspace uses `../craft-libs` path deps; bump that ref if craft-libs is updated locally); bundles cloudflared in `tools/`. The repo `Kawaii-Inosuke/figma-opensource` is PUBLIC (user's choice): downloads must NEVER contain `team.key`; it is handed to designers once by hand, and updates keep it. Tag builds set `LUMEN_RELEASE` (tag without v). UPDATES: `crates/ui-egui/src/lumen_update.rs` reads the public releases/latest at start + every 6 h (dev builds never check), asks Update now / Later (Later = ask again next start), downloads the asset for the OS, unpacks (Windows System32 tar.exe, Mac ditto, Linux tar), renames the running exe / Lumen.app to `.<name>.old`, moves the new one in, spawns a waiter (Wait-Process / kill -0 loop) that starts the new version after exit, then sends the normal Close (cloud uploads finish first). Leftovers removed at next start. Untested end to end until two tagged releases exist; Mac/Linux never run. The user commits and pushes; never commit for them. First green build: 2026-12-21.
   - DONE 2026-12-21, CLOUD FILES + LIVE COLLAB (the user's design). Code: `crates/ui-egui/src/cloud.rs` (worker, file cycle, takeover, quit wait), `cloud/github.rs` (REST client), `cloud/tunnel.rs` (cloudflared quick tunnel), `home/cloud_files.rs` (Home → Cloud files page, the New cloud file dialog, and the settings window, also reachable from Preferences → Cloud files…). Control methods: `cloud.status/list/open/create`; `app.quit` waits for uploads.
     - Repo `Kawaii-Inosuke/lumen-files` (private). The token is in `../lumen-github-token.txt`: never print it. Each designer pastes their own token in the settings (stored in `%APPDATA%\Lumen\cloud.json`).
     - Storage: `main` holds `Brand/Name.lumen` (each version is a commit). A live branch `lumen-live/<fnv key>` holds `live.lumen` (quick save); its head commit message is the note JSON (host, install, wss join url). The commit date tells freshness; stale after 90 s.
     - Claims are atomic (POST ref / fast-forward PATCH). A quick save is one PUT contents request every 10 s when changed, plus a heartbeat every 30 s. A version goes to main every 10 min and on close; the branch is restarted at each version and deleted on close. The writes budget is 450/h: quick saves stretch to 30 or 60 s when it runs low.
     - A guest takes over only when the host's note is stale or gone. If the host's head keeps changing, the guest rejoins instead.
     - cloudflared lives in `target/release/tools/` (downloaded on first use).
     - TESTED on 12-21 with two instances (separate LUMEN_CONFIG_DIR) against the real repo and tunnel, all PASS: create, join, edits both ways in about 1 s, quick saves, host quit and version, guest takeover (about 28 s), final version, branch removed. Test files removed from the repo.
     - Not yet tested: a host crash (takeover after 90 s), two real computers, large files (tens of MB).
     - Ideas: version history UI; replace the Share button's craftapps server with the tunnel; a cloud status mark on tabs.
   (Older notes: the local model was dropped (too slow on the GTX 1650).** Don't restart Ollama or the downloads unless the user asks. To run brand-agents, ask the user for a cloud API key (brand-agents/.env). The notes below are kept for reference only.
   **SPEED FINDINGS, 2026-12-19 afternoon:**
   - The GTX 1650 has 4 GB. With default settings Ollama put only 14/37 layers on the GPU, giving 1-3 tok/s; one family call took 26 min.
   - Forcing `num_gpu 37` gives 42-48 tok/s for generation, but image prompts then crawl (6 tok/s), because VRAM overflows into shared memory.
   - `num_gpu 32` gives 20 tok/s on prompts and 25 tok/s generation (103 s total on the image test). Untested: 28-30, which may balance better.
   - Server settings now: `OLLAMA_CONTEXT_LENGTH=8192`, `OLLAMA_FLASH_ATTENTION=1`, `OLLAMA_KV_CACHE_TYPE=q8_0`, `OLLAMA_NOPRUNE=1`.
   - The thinking model (qwen3-vl:4b) over-thinks: more than 4800 tokens on the family step with no answer. `qwen3-vl:4b-instruct` (no thinking) is downloading. Once it is in, create a Modelfile variant with the best `num_gpu` (a `qwen3-vl-gpu:4b` test variant with num_gpu 37 exists, too high). Then re-run FCC with `--model <that variant>`: measure, scout and curate are cached, so it resumes at families.
   **Claude's hand-written Aptiva guide is in `brand-agents/reference/aptiva-by-claude/` (DESIGN.md + critic_rules.md).** It is the yardstick: after the Aptiva agent run, compare it with `canvas-mcp/design-systems/aptiva/` (palette, fonts, sizes, families, imagery grade). Fixes on 12-19:
   - qwen3-vl always thinks, so local models get +3000 tokens (`BRAND_AGENTS_THINK_TOKENS`).
   - Truncated replies are salvaged (`llm._close_truncated`).
   **qwen3-vl:4b DOWNLOADED (3.3 GB).** The live FCC run is in progress: `brand-agents analyze ../canvas-mcp/design-systems/fcc/past --id fcc-test --provider ollama --tier small --no-install`, writing to `runs/fcc-test` (it does not touch the real fcc system). After it, run Aptiva: `--id aptiva`, source `D:\91Ninjas work projects\Aptiva`, installed. The stage cache resumes if a run is interrupted. (Earlier, 10:02: the download was restarted.) IMPORTANT: always start `ollama serve` with `OLLAMA_NOPRUNE=1`. Without it, Ollama deletes partial downloads on every start, which is why the download restarted from zero twice. Also on 12-19: the planner now reads the slide count from the brief ("3 slides") and keeps the brand's own format unless the user names a ratio. `design-copilot/README.md` is written. (Old notes: PAUSED by user 2026-12-18 night.) At pause: blob ee8b (839 MB) complete, blob 02fb at about 392 MB / 2.5 GB. Ollama is stopped. To resume: start `ollama serve` from the `.toolchain` cwd (OLLAMA_MODELS=.toolchain\ollama-models, host 127.0.0.1:11434, OLLAMA_CONTEXT_LENGTH=16384), then run the `ollama pull qwen3-vl:4b` retry loop. It should continue from the partial file. (Earlier status, 18:00: the pull keeps failing with EOF from the CDN. The 800 MB blob is complete and the 2.4 GB blob is partial; `ollama list` is empty. The Ollama server runs from the `.toolchain` cwd. Fallback: put a cloud key in `brand-agents/.env`.) Then: finish the Ollama model download (`qwen3-vl:4b`; the pull resumes when re-run), then live brand-agents runs on FCC and Aptiva.

## Brand analysis agents (`brand-agents/`), started 2026-12-18
These agents turn a folder of a client's past designs into a design system, installed into `canvas-mcp/design-systems/<id>`. The canvas MCP runs them through the `analyze_brand` and `analyze_brand_status` tools. Start with the README and `docs/ANALYSIS-NOTES.md`.
- [x] Measurement layer: colours, accents, fonts, sizes, formats, margins, backgrounds, OCR. Checked on Aptiva and FCC.
- [x] Agents: scout, curator, family, typographer, voice, synthesizer and critic. Rule checks feed back to the synthesizer, and output is rendered into the FCC format.
- [x] Offline end-to-end test with a stub model: `uv run python tests/test_offline.py <folder>`.
- [x] MCP hook: start, status and failure path tested.
- [ ] Live runs on FCC and Aptiva. Local model: `.toolchain/ollama/ollama.exe serve`, with `OLLAMA_MODELS=.toolchain/ollama-models`, model `qwen3-vl:4b`. Or put an API key in `brand-agents/.env`.
- [ ] Commands: `D:\91Ninjas\uv.exe run brand-agents analyze "<folder>" --id <id>`. Set `UV_CACHE_DIR=.toolchain/uv-cache`, and `TEMP` under `.build-tmp`.

## Status (at pause)
- [x] Repo cloned into `figma-opensource/`. The published repo has no root `Cargo.toml`, so it was rebuilt by hand. Dependencies come from `../craft-libs` (pinned rev d45308b704…).
- [x] Manifest fixes so far: `imbl` serde feature, `zip` 9.10, `sha1`/`sha2` 0.10, `ureq` json, and craft-* feature flags (see the `features =` entries in `Cargo.toml`).
- [ ] App build: the engine compiled. Left to build: agent, mcp, collab, ui-egui, and the app binary.
- [x] MCP server in `canvas-mcp/`. The protocol smoke test passes (`npm run smoke`).
- [x] FCC design system copied into `canvas-mcp/design-systems/fcc/`.
- [x] Claude Desktop (Windows) config has `design-canvas` → `node canvas-mcp/src/server.js` (backup: `claude_desktop_config.json.bak-design-canvas`).
- [ ] Live test: `node canvas-mcp/test/smoke.js --app` (starts the app, installs FCC, makes two designs side by side, edits one).

## Resume on Windows
The toolchain lives entirely on D in `.toolchain/`: Rust (gnullvm host) and llvm-mingw. Users' env vars RUSTUP_HOME, CARGO_HOME and PATH point at it.
```powershell
cd "D:\91Ninjas work projects\design system\figma-opensource"
$env:TEMP = "D:\91Ninjas work projects\design system\.build-tmp"; $env:TMP = $env:TEMP
cargo build --release -p lumen -j 3      # -j 3: low RAM, C drive page file
```
Still on C (needs admin to remove): VS Build Tools. Run `& "C:\Program Files (x86)\Microsoft Visual Studio\Installer\InstallCleanup.exe" -full` in an admin PowerShell.

## Resume on Linux
The Windows `target/` and `.toolchain/` are useless on Linux. Build fresh:
```sh
# rustup (stable ≥ 1.95), plus: build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libgtk-3-dev
cd "design system/figma-opensource"
CARGO_TARGET_DIR=target-linux cargo build --release -p lumen -j 4
```
- `Cargo.toml`, `Cargo.lock` and `../craft-libs` stay as they are. Keep `craft-libs` next to `figma-opensource`.
- MCP: `cd canvas-mcp && npm install`, then point Claude at `node canvas-mcp/src/server.js` and set `DESIGN_CANVAS_APP=<path>/target-linux/release/lumen`.
- FCC also lives in the old 91 Studio data folder on Linux (`~/.local/share/91studio/clients/fcc`). A copy is already in `canvas-mcp/design-systems/fcc`.
