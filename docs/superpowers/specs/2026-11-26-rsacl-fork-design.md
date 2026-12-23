# rsacl fork of RustDesk — what the fork changes (2026-11-26, KST)

The binding design is rs-acl `docs/superpowers/specs/2026-11-26-ra-one-exe-design.md` (branch `ra-one-exe`), with
its plan `docs/superpowers/plans/2026-11-26-ra-one-exe.md` (Global Constraints, Task 3) and the measurement note
`docs/superpowers/notes/2026-11-26-rustdesk-measure.md`. This file records only how the fork carries it out and the
choices the brief left to the fork.

Upstream base: RustDesk 1.5.5 (merged 2026-12-23; 1.5.3, master `a0c0963c4`, before). Newer upstream releases are merged
with the next fork change (yoros, 2026-12-08).

## Where the code is

- `src/rsacl.rs` and `src/rsacl/acl.rs` hold everything; upstream files get call sites only: `common.rs`
  (`load_custom_client` calls `rsacl::apply_settings`), `core_main.rs` (`rsacl::enter` for a start with no
  arguments), `flutter_ffi.rs` (`main_get_common` / `main_set_common` keys `rsacl-*`), `rendezvous_mediator.rs`
  (`rsacl::no_inbound` forces relay), `server/connection.rs` (`SessionKey::name`), `flutter/lib/main.dart`
  (`runRsaclApp`), `flutter/lib/desktop/pages/rsacl_page.dart` (the window), `flutter/pubspec.yaml` (assets).

## Settings

- Applied in every process of the exe (main window, connection manager, installed service), as override,
  built-in and hard settings: the server, key and every option of the plan's Global Constraints, plus
  `direct-server = N`, `disable-tcp-listen = Y` and `hide-elevate-button-in-accept-window = Y`.
- Both editions, since 2026-12-23 (yoros' card for the employee edition): `access-mode = custom` is an override, and
  the file name RustDesk would read a server from (`RUSTDESK_APPNAME`) is replaced at start.
- `api-server = https://acl.rsautomation.co.kr/rd` (override): the controlled side posts its connection audits
  (`<api>/api/audit/conn`: `action: "new"` with the helper's IP, then a record without `action` carrying
  `peer: [helper RustDesk ID, helper name]` and `type` once the helper is accepted, then `action: "close"`, all
  joined by `conn_id`) and its heartbeat to rs-acl. The audit poster counts only a 2xx with an EMPTY body as
  stored; any other 2xx body or a 5xx is retried after 10 s and 30 s with the same `nonce`, a 4xx is dropped at
  once. Without this option RustDesk derives `http://rd.rsautomation.co.kr:21114`, where nothing answers.

## No listening socket (no Windows Firewall prompt)

- The measured prompt came when a helper connected: the helper's RustDesk asked for a TCP punch and the PC opened a
  listener on its rendezvous port. The code paths that bind an inbound socket on the controlled side are the TCP
  punch listener (`punch_tcp_until_connected`, `accept_connection_`), the UDP punch (`udp_nat_listen`), the IPv6
  punch (`start_ipv6`), the LAN listen of a `FetchLocalAddr` (`handle_intranet_`), the WebRTC answerer, the direct
  access server (`direct_server`, option `direct-server`) and LAN discovery (`lan::start_listening`, installed only).
- `no_inbound()` makes `handle_punch_hole` and `handle_intranet` relay and skips the WebRTC answer; `direct-server`
  is forced off; LAN discovery never starts in a portable run. What stays is the outbound UDP registration socket on
  an ephemeral port, which raised no prompt on either test PC.

## The employee's run

- A start with no arguments of a copy that is not the installed one: one instance per session (named mutex
  `Local\rsacl-ra-employee-window`; a second start brings the first window forward and exits), then the worker
  waits until the ID is registered (`status_num == 1`, 1–10 digits; a 29-bit MAC-derived ID can be short), sends `ra/request`, and watches the
  authorised connections for the helper's name.
- The installed copy (a helper's PC, installed with `--silent-install`) keeps RustDesk's own window.
- 닫기, 지원 끝내기 and the window's close: the page calls `main_get_common("rsacl-quit")`, which withdraws
  (3 s timeout), closes every session and ends the connection manager on the caller's thread and answers; the
  page then destroys its window and exits from the platform thread. A watchdog terminates the process 10 s after
  the request. The sessions close through `AUTHED_CONNS`' channel, whose `Data::Close` upstream means "privacy
  mode by another"; while `rsacl::is_ending()` that arm sends the plain "Closed manually by the peer" instead
  (`server/connection.rs`), so the helper sees an ordinary end. (The first build hid the window and called `exit` from a background thread; on RS-OP-KPMG the
  process stayed with the session and the request open.)
  Logoff: a hidden top-level window withdraws on `WM_ENDSESSION` (3 s timeout); the request also expires after 2 h.
- Errors show no number and the retired `ra/rsacl-ra.ps1` wording; a failed request is not retried (the text tells the
  employee to press [원격 지원 요청] again).

## Accept window

- Kept as RustDesk draws it (helper name, 수락, 취소). "수락 및 권한 상승" is hidden: the employee is a standard
  user, so it would only raise a UAC prompt for an administrator's password that the helper cannot see.

## Dealer edition (`rsa-support.exe`, 2026-12-23)

Binding design: rs-acl `docs/superpowers/specs/2026-12-23-ra-dealer-edition-design.md`. What the fork chose:

- **Selection.** CI packs the same build twice; in the dealer package `rustdesk.exe` is renamed `rsa-support.exe`
  (`DEALER_EXE`), and `Edition::of_exe` reads the running exe's name. The packer takes the extraction folder from that
  name too (`%LOCALAPPDATA%\rsa-support`), and every process the exe starts (connection manager, elevated helper) runs
  under it. The downloaded file's own name plays no part. A build-time flag would compile the crate twice; a marker file
  would still need a packer change for the folder.
- **Own app name `RSA-Support`, as an upstream custom client has.** RustDesk names the config folder, the IPC pipe
  and its process lookups after it. A Windows build refuses an IPC peer whose exe path differs
  (`ipc/auth.rs`), so under the name `RustDesk` the dealer exe got no ID on a PC where the official RustDesk was
  installed or open, which is where dealers come from.
- **Own ID.** RustDesk derives the ID from the MAC address, so two hosts on one PC would register one ID with two keys;
  the server keeps the last key and the other host, perhaps an installed official RustDesk with unattended access,
  stops being reachable. The first start therefore picks a random 9-digit ID above the 29-bit derived range and keeps
  it. A dealer's ID so differs from the one the official exe showed.
- **No acl, no API server.** The dealer worker only reads the registration and the connected helpers; the end of
  support withdraws nothing and no PC key is made. `register-device = N` makes `get_api_server` empty, so heartbeat,
  sysinfo and audits are not posted; an empty `api-server` alone would make RustDesk derive
  `http://rd.rsautomation.co.kr:21114`. The flag also travels in `RegisterPk`, where hbbs OSS 1.1.16 does not read it.
- **File name.** Besides the rule for both editions under Settings, `disable-installation = Y` keeps a name ending in
  `install.exe` from installing.
- **Card.** Ready while the ID is registered; error after 20 s without registration, counted from the start or from the
  last time it was registered; back to ready by itself. A connected helper outranks both.
- **Own** window title (`rsacl-title`) and instance mutex (`Local\rsacl-ra-dealer-window`).
