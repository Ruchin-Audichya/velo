# Releasing Velo

Nobody builds a release by hand. GitHub builds it, tries it and publishes it,
and Velo brings it to the people who have it.

## Every release has a number and a name

The number follows [semantic versioning](https://semver.org): `2.0.1` for fixes,
`2.1.0` for new things, `3.0.0` for a new era. The name is a few friendly words
that fit the day or the work. It is written once, in
[`packaging/release/CODE_NAME`](../packaging/release/CODE_NAME), and shows in the
release's title and in What's new inside Velo.

| Version | Name | Why |
| --- | --- | --- |
| 2.0 | Twelve Grapes | Out as the new year begins, when people in Spain and Latin America eat twelve grapes at midnight, one for each month, for luck. For good luck and good love ahead. |

## Making one

1. Start it:

   ```sh
   python3 packaging/release/new-version.py 2.0.1 "Code Name"
   ```

   That changes the number everywhere, sets the name, and begins the release
   notes (`packaging/release/plans/2.0.1.md`) and the changelog entry. Write
   both in plain words, add the name to the table above, and merge the change
   into `main` like any other.
2. Open [Actions, Release](https://github.com/Ruchin-Audichya/velo/actions/workflows/release.yml),
   press **Run workflow** and leave **publish** unticked. That is a practice run.
   It builds the Windows, macOS and Linux packages, installs and upgrades with
   them on test machines, compares every checksum, and starts the finished
   programs to see that they reach WhatsApp. The packages are under
   `checked-files` when it ends, to try yourself.
3. Run it again with **publish** ticked. It does the same work and puts the
   release out at the end. If any step fails, nothing goes out.

A release that exists is never changed. A mistake is mended by the next number.

To publish at a set hour, write a plan (`plans/<version>.env`) and set the hour
in `publish.yml`, as 2.0.0 did.

Afterwards, the [Scoop bucket](https://github.com/Ruchin-Audichya/scoop-velo),
the [Homebrew tap](https://github.com/Ruchin-Audichya/homebrew-velo) and WinGet
need the new version and checksums. They are separate repositories, and this
one is not allowed to write to them.

## How it reaches people

2.0 looks for a release and waits for your click to install it. From the version
after 2.0 on, Velo looks for a release twenty seconds after its window opens and
once a day after that, downloads it in the background and checks it against the
published SHA-256.

| Installed from | What happens then |
| --- | --- |
| Velo Setup on Windows | It goes in after the window is closed, never during a call. The background service starts again, so messages keep arriving. A version that fails three times waits for a click. |
| `.deb`, `.rpm`, `.pkg.tar.zst` | It waits for a click, because the system asks for a password. |
| `.tar.gz` | It waits for a click. |
| Windows portable zip | It waits for a click, which opens Velo Setup. |
| macOS, Scoop, Homebrew | Not by itself. Download it, or use the package manager. |

Settings, Updates has a switch for looking and a switch for the rest.

Whoever can publish a release here can put a program on every one of those
computers. The checksum proves that a file arrived whole, not who made it. Keep
two-factor sign-in on for every account that can write to this repository.
