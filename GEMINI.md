Read and follow AGENTS.md in this folder. Most important: after changing the app, run
`powershell -ExecutionPolicy Bypass -File scripts\rebuild.ps1 -Note "<what changed>" -By antigravity`
(bumps the version, checks, builds into target\). Never hand-edit version numbers.

@AGENTS.md
