$ErrorActionPreference = 'Stop'
if ($env:STASH_HIT -ne 'true') {
    $cargoArgs = @('--release','--locked','--manifest-path','winutil/third_party/stash/Cargo.toml','--target-dir','target/stash-build','--bin','stash')
    $messages = cargo test @cargoArgs --no-run --message-format=json
    if ($LASTEXITCODE) {
        $messages | ConvertFrom-Json | Where-Object { $_.reason -eq 'compiler-message' } | ForEach-Object { $_.message.rendered }
        throw 'Session test build failed'
    }
    $tests = @($messages | ConvertFrom-Json | Where-Object { $_.executable -and $_.target.name -eq 'stash' -and $_.profile.test })
    if ($tests.Count -ne 1) { throw 'Expected one Stash test executable' }
    New-Item -ItemType Directory verified | Out-Null
    Copy-Item -LiteralPath $tests[0].executable -Destination verified/session-tests.exe
}
$results = & ./verified/session-tests.exe 'app::session::tests' | Out-String
$results
if ($LASTEXITCODE -or !($results -match 'test result: ok\. ([5-9]|[1-9]\d+) passed; 0 failed')) {
    throw 'Missing or failed Stash session tests'
}
foreach ($case in 'smooth_pin_follows_floating_bar','smooth_google_token_forms','smooth_embedded_editor_and_google','smooth_sections_return_to_quick_tabs','smooth_drive_shared_lists','smooth_quick_search','smooth_empty_tabs','smooth_popup_fades') {
    $result = & ./verified/session-tests.exe $case | Out-String
    $result
    if ($LASTEXITCODE -or !($result -match 'test result: ok\. 1 passed; 0 failed')) {
        throw "Missing or failed Stash integration test: $case"
    }
}
