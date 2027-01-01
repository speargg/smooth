# Stash on Smooth and SpeaR

## Dedicated Google project

1. Use the dedicated SpeaR Stash Google Cloud project 247553837421. Keep it separate from spear.top and the Firebase project.
2. Enable Google Drive API at https://console.cloud.google.com/apis/library/drive.googleapis.com .
3. In Google Auth Platform choose Get started. Set an app name, support email, External audience and contact email. Keep the app in Testing and add a separate test account under Audience.
4. Under [Data Access](https://console.cloud.google.com/auth/scopes?project=247553837421) choose Add or remove scopes. If necessary use Manually add scopes, Add to table, Update and Save. Add only `https://www.googleapis.com/auth/drive.appdata`. The clients use the hidden app data folder. Do not select full Drive.
5. Under Clients check Android client 247553837421-h33rep641g0iok1aeq3ruvdbkqa05u26.apps.googleusercontent.com for `top.spear.profile` with signing SHA-1 `66:B3:FC:29:90:5E:F7:B0:38:08:1A:32:87:B4:4A:EE:2F:50:93:E1`. This is the rotated release signer. For debug builds register the debug SHA-1 separately using the output of `gradlew.bat :app:signingReport`. Restrict tests to synthetic records.
6. Use Desktop client 247553837421-tc6elsfr67mr8d23eo93ka1tdhh6ub56.apps.googleusercontent.com. On first connection select its original downloaded JSON in the Windows file picker. An optional automatic location is `%APPDATA%\Smooth Stash\google-desktop.json`. Keep this file private, never commit it or send it in chat. After a successful link, remove the downloaded file and any copies from Downloads. The saved link is encrypted under the vault key and protected by current-user DPAPI. Keep the original client configuration in secure storage in case you need to connect again.
7. For public access the project owner must complete Google’s publication and consent requirements. Test credentials can expire. A successful build alone does not validate account access.

## First use and migration

- Save a separate encrypted Stash backup on each device. Keep the corresponding master passwords. The password cannot be recovered by Google.
- For an existing folder link, first let both ends finish syncing. Keep a copy of the old exchange document. Disconnect the phone first and then the PC. The older Windows unlink action can remove the shared document. Do not run both transports against the same history.
- Open WinUtil → Stash → Synchronization or SpeaR → Stash → Settings → Your PC. Unlock the local vault. On a new installation create a local vault using the same master password first.
- Choose Continue with Google. Confirm the account and encrypted snapshot count. Connect the first device with its local master password and wait for Synced before connecting the second. Use the first vault's password to join. Confirm the merge only after checking the account. The merge preview gives counts, not a record-by-record diff.
- Each installation writes a distinct encrypted Stash board. Files are named with a new random public KDF salt and random installation ID. The old QR secret is never published. If two separate first setups produced different salts, stop and retain both backups. The clients refuse to overwrite either history. Password conflicts can be reviewed in Earlier passwords.
- Changes remain in the local encrypted vault. Retry after unlocking, returning to the app or using Sync now. Android retries while Stash is visible. An inaccessible or sleeping phone cannot promise immediate synchronization. A network failure does not stop local codes or password access. A missing previously uploaded file pauses writes. A batch over 32 MiB or an incomplete listing is rejected.
- Disconnect retains local and remote data. Revoke the grant separately in Google Account if needed. Changing a local password does not rotate existing cloud snapshots. On Windows reconnect if the old protected link no longer opens. Never rely on cloud sync as your only backup.
- To recover, disconnect first, preserve the current files, then use Stash Backup and the password from the time of the copy. Automatic pre-merge copies are named `before-drive-*.vault` in the local vault directory. On Android this directory is app-private. Make an accessible encrypted backup via the existing backup screen before connecting. Do not uninstall or clear app storage to repair a connection.

## Current limitations

Smooth hosts the page of section shortcuts. The original Stash renderer still owns the popup and detail windows. The optional extended session lives in memory from the master-password check and overrides idle and close timers. It ends on manual lock, Windows lock or process exit. Anyone using the unlocked profile may read the vault during that interval. Keep the short timer on shared PCs. The Android locking policy is independent.

Before relying on this with real data, exercise both directions with disposable credentials, verify matching TOTP codes, disconnect the network, change each side, restart and reconnect. Verify a concurrent edit in password history, revocation of Drive consent, backup recovery, screen locking, clipboard cleanup and Autofill on each platform.
