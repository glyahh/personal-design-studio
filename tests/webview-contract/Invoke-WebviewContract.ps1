param([Parameter(Mandatory)] [string] $FixtureRoot)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
if (Test-Path -LiteralPath $FixtureRoot) { throw 'Choose a new directory for the isolated fixture' }
$fixture = (New-Item -ItemType Directory -Path $FixtureRoot).FullName
$dist = (New-Item -ItemType Directory -Path (Join-Path $fixture 'dist')).FullName
$tauri = (New-Item -ItemType Directory -Path (Join-Path $fixture 'src-tauri')).FullName
foreach ($entry in @('src', 'icons', 'capabilities', 'Cargo.toml', 'Cargo.lock', 'tauri.conf.json')) {
    Copy-Item -LiteralPath (Join-Path $project "src-tauri/$entry") -Destination $tauri -Recurse
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'fixture-main.rs') -Destination (Join-Path $tauri 'src/main.rs') -Force
Add-Content -LiteralPath (Join-Path $tauri 'src/asset_preview.rs') -Value (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'fixture-seed.rs'))
Add-Content -LiteralPath (Join-Path $tauri 'src/catalog.rs') -Value @'
pub(crate) fn contract_fixture_grant() -> AuthorizedAsset {
    AuthorizedAsset {
        repository: "studio/fixture".into(),
        version: AssetVersion::checked("assets/fixture", &"a".repeat(40)).unwrap(),
        key: String::new(),
        valid: Arc::new(AtomicBool::new(true)),
        local: None,
    }
}
'@
Add-Content -LiteralPath (Join-Path $tauri 'Cargo.toml') -Value "`n[[bin]]`nname = `"studio-preview-contract-fixture`"`npath = `"src/main.rs`"`n"

$capability = Join-Path $tauri 'capabilities/gallery.json'
$data = Get-Content -Raw -LiteralPath $capability | ConvertFrom-Json
$data.permissions = @('allow-fixture-ping')
$data | ConvertTo-Json | Set-Content -LiteralPath $capability
Set-Content -LiteralPath (Join-Path $tauri 'build.rs') -Value @'
fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&["fixture_ping"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).unwrap();
}
'@
Set-Content -LiteralPath (Join-Path $dist 'index.html') -Value '<!doctype html><title>Studio preview fixture</title><script src="/host.js" defer></script><h1>Preview fixture only</h1>'
Set-Content -LiteralPath (Join-Path $dist 'host.js') -Value @'
window.fixtureError = (message) => { window.contractError = message; };
window.showFixture = async (url) => {
  try {
    if (await window.__TAURI_INTERNALS__.invoke("fixture_ping") !== 1) throw new Error("Trusted IPC positive control failed");
    const frame = document.createElement("iframe");
    frame.title = "Synthetic contract fixture";
    frame.setAttribute("sandbox", "allow-scripts");
    frame.addEventListener("load", () => { window.contractFrameLoaded = true; });
    addEventListener("message", async (event) => {
      if (event.source === frame.contentWindow && event.origin === "null") {
        try {
          const hostCommandCount = await window.__TAURI_INTERNALS__.invoke("fixture_ping");
          window.contractResult = { ...event.data, hostCommandCount };
        } catch (error) {
          window.fixtureError(String(error));
        }
      }
    });
    frame.src = url;
    document.body.append(frame);
  } catch (error) {
    window.fixtureError(String(error));
  }
};
'@

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $project 'src-tauri/target' }
cargo build --locked --release --target x86_64-pc-windows-msvc --target-dir $target --features tauri/custom-protocol --manifest-path (Join-Path $tauri 'Cargo.toml') --bin studio-preview-contract-fixture
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
node (Join-Path $PSScriptRoot 'probe.mjs') (Join-Path $target 'x86_64-pc-windows-msvc/release/studio-preview-contract-fixture.exe') $fixture
exit $LASTEXITCODE
