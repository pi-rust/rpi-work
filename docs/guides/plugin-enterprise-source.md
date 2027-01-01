# Prepare one enterprise plugin for offline import

[简体中文](plugin-enterprise-source.zh-CN.md)

Run [prepare.py](../../examples/work-plugin-enterprise-source/prepare.py) yourself on a trusted POSIX machine with Python 3.9+ and a private interactive terminal. The script uses the standard library. Login and download require access to the enterprise service. Review and import can happen offline on another machine. WorkrPi does not start the script. No plugin, worker, session or WorkrPi CLI receives the token or any new permission.

## Before signing in

1. Confirm the **single HTTPS origin** and public OAuth client ID with your administrator. Use a DNS name with a domain or a canonical IPv4 address and optional explicit port. Omit trailing slash, path, credentials, query and fragment. Use a trusted environment and CA store. If `SSL_CERT_FILE` is set, only that PEM trust bundle is loaded. Accept a CA bundle only from an independently verified administrator. TLS 1.2+ with certificate and hostname checks is required. Proxies and redirects are unsupported.
2. Obtain the exact plugin ID, full SemVer and lowercase SHA-256 of the **complete uncompressed TAR** through an independent trusted release channel. A hash from the download service alone does not establish publisher identity. Verify that your device policy permits this version from `direct` before proceeding.
3. Choose an unused filename inside a trusted private directory supporting hard links. Use a directory you own without group or other write access. Avoid shared terminals, recording and shell tracing. Never supply a client secret, device code or token on the command line. Substitute your verified values for the placeholders below. The example domain is reserved.

```sh
python3 -I -B examples/work-plugin-enterprise-source/prepare.py \
  --origin https://plugins.example.invalid --client-id workrpi-public \
  --id enterprise.guide --version 1.2.3 --sha256 "$TRUSTED_SHA256" \
  --output ./guide.tar
```

Open the displayed verification address yourself in a trusted browser. Check the exact origin and the client, account and read permission before entering the short user code. Stop on an unexpected redirect or request. Return to the same terminal and type `DOWNLOAD` only after approval. This authorizes polling and one download. Other input or Ctrl+C cancels. If necessary, revoke the grant at the issuer. Cancellation cannot revoke an authorization already granted there.

Only verified bytes are published under the new name, with mode at most `0600`. The tool never extracts, installs or runs archive content. A network failure, denial, expiry, wrong identity, bad digest, malformed response or existing destination stops the operation. Check the destination before retrying with a fresh login. Python cannot guarantee memory erasure. Use a trusted machine without process tracing or memory capture.

## Review and import separately

Recheck the SHA-256 on the target machine against the independent value, especially after transfer. Inspect the [manifest, resources and requested permissions](work-plugin-spec.md). Check compatibility and publisher approval. The preparation tool checks archive structure and identity only.

For a static reference card compatible with [offline kits](plugin-kit.md), create `kit.json` next to `guide.tar` with the independently verified hash in place of the placeholder. Run `rpi-work plugin-kit inspect ./kit.json` to review without registration. Kit limits include 1 MiB per TAR and a restricted set of static contributions. For other packages use the desktop TAR preview and review the code and dependencies separately.

```json
{"schemaVersion":1,"packages":[{"archive":"guide.tar","id":"enterprise.guide","version":"1.2.3","sha256":"<trusted lowercase SHA-256>","stage":1}]}
```

Only after approval, run the following commands manually. `install` commits the installation and implies trust in bundled native code.

```sh
rpi-work install ./guide.tar
rpi-work list
```

A fresh local TAR registration has no catalog source. [Device policy](plugin-policy.md) matches `direct`. Approvals tied only to a private HTTPS index or a `local:` catalog do not match. Keep the policy intact and use the approved catalog workflow if required. Do not pass `--source` with the TAR. `update --all` skips direct-only installations. Review each subsequent TAR independently.

## Enterprise service contract

This is a narrow RFC 8628 profile. Provide all three endpoints on the exact origin. Each response needs a single positive decimal `Content-Length` and no content or transfer encoding. OAuth responses use UTF-8 `application/json` up to 16 KiB, without duplicate keys. No endpoint discovery, cookies, client secret, refresh or token persistence is used. The server must enforce the intended account, audience, package entitlement and revocation at download time.

| Request | Expected response |
| --- | --- |
| Form POST `/oauth/device_authorization` with `client_id` and `scope=plugins.read` | HTTP 200 with `device_code`, `user_code` (4–32 ASCII letters, digits or hyphens), same-origin `verification_uri` with simple path segments of letters, digits, `_` or `-`, positive integer `expires_in` and optional positive `interval` in seconds. |
| Form POST `/oauth/token` with `client_id`, `device_code` and `grant_type=urn:ietf:params:oauth:grant-type:device_code` | HTTP 400 `authorization_pending` waits again. `slow_down` adds five seconds to all subsequent waits. Other errors stop. HTTP 200 requires `token_type=Bearer`, `access_token`, exact `scope=plugins.read`, `expires_in` of 1–300 seconds and no `refresh_token`. |
| GET `/plugins/{id}/{version}.tar` | HTTP 200 with the requested archive. Only this request carries the bearer token. The path never comes from an OAuth response. |

The five-minute total authorization and download deadline includes user input. Device expiry limits polling and token expiry limits download. The default poll interval is five seconds, including before the first poll. Socket timeout is at most 15 seconds. The client keeps credentials only in process memory and omits server details from errors.

Use POSIX USTAR up to 32 MiB including padding, at most 512 entries, regular files and nonempty directories only, and one root UTF-8 `plugin.json` up to 64 KiB with matching `id` and `version`. Use portable ASCII paths (160 bytes, 12 segments, 96 bytes per segment). Links, PAX/GNU headers, duplicate or case-conflicting paths, file/directory conflicts, traversal, missing end blocks and trailing payload are rejected.

## Offline verification

Run `python3 -I -B tests/e2e/enterprise-source.py /path/to/rpi-work` using a trusted prebuilt CLI with `plugin-kit` and a local `openssl` command for temporary test certificates only. The test uses loopback TLS, a pseudoterminal, generated credentials and a disposable registry. It checks consent, refusal, expiry, redirect and size limits, malformed archives, digest, CLI review, policy denial and direct registration. It does not use a real identity provider or exercise browser login, native packages or production policy signatures.
