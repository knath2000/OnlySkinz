# Skin Download Retries

Session date: 2026-12-27

## The problem

"Download All" on Diana reported 19 of 35 skins as failed. The files exist, but
`raw.githubusercontent.com` was randomly answering `503 Backend.max_conn reached`
while GitHub's status page showed no incident. In a check of 15 Diana files, 4
worked on the first try and all worked within 5. The app tried each file once.

The original errors were not recorded: the reason only went to stderr, which is
not kept for the installed app. The cause comes from repeating the same requests.

## What happens now

In `src-tauri/src/commands/skins.rs`, for single and batch downloads:

1. GitHub is tried up to 3 times, waiting 0.5s and then 1s. Retried: 429, 5xx,
   connection errors, cut-off reads and empty files. Other 4xx answers are not.
2. If GitHub still fails, jsDelivr (a public mirror of GitHub repositories) is
   tried once. It is second because it can lag behind the repository.
3. After 5 skins in a row fail, the rest of the batch gets one try per source
   until one succeeds, so a long batch does not crawl while offline.

Downloads stay one at a time, to avoid adding load on GitHub.

## Log

Failures and a summary of each batch are written to:

```text
~/Library/Application Support/com.onlyleague.onlyskinz/download.log
```

## Testing against the real files

```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib -- --ignored --nocapture diana
```

## Results

Checked on 2026-12-27, while GitHub was still answering 503:

- The test above downloaded 35 of 35 skins: 6 after a retry, 20 from the mirror.
- Download All in the installed app fetched the missing 14 of 14 skins: 3 after a
  retry, 4 from the mirror.
