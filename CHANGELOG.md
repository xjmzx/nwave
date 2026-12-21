# Changelog

## 0.1.0 (unreleased)

First version: a small player for samples and loops.

- **Play** FLAC, MP3, AAC/M4A, WAV, AIFF and Ogg, from a folder browser or
  opened directly.
- **Loop** a whole sample or a marked region, exact to the sample, with zoom and
  a ruler.
- **A and B**: load two samples, switch between them or cross-fade. They share
  one loop and stay in step. Each remembers its folder. While both are heard,
  their waveforms are drawn over each other, brighter where they overlap.
- **Bounce** what is heard to a 24-bit WAV, one pass of the loop.
- **Nostr key**: paste one in and it is kept in the system keychain. Nothing uses
  it yet; publishing comes later.

Used and tested on Linux and on an Apple silicon Mac. There is no Windows build.

Known limits:

- No Opus, and no files longer than about 45 minutes.
- A and B need the same sample rate to be bounced together.
- Pausing cuts the sound without a fade.
- A Mac will not go to sleep by itself while nwave is open.
