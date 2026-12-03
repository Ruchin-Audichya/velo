# Changelog

Every release, newest first. The full notes, with downloads, are on the
[releases page](https://github.com/Ruchin-Audichya/velo/releases).

## 1.5.1

**Fixed**
- **Linux and Mac: notifications now make a sound** ([#4](https://github.com/Ruchin-Audichya/velo/issues/4)). The banner always showed, but the chime was Windows-only. Velo now plays its own message and group chimes on every desktop, follows GNOME's Do Not Disturb and per-app Sound switch, and stays quiet in Focus mode and quiet hours.
- **Linux and Mac: incoming calls ring** when the window is closed.
- **Linux and Mac: Settings → Notifications** now has Message sounds, Volume and Preview; Linux also gets **Start Velo when you sign in**.

## 1.5.0

**Fixed**
- Voice notes no longer fail with "The microphone could not be opened" or "Could not prepare that audio". Velo tries the device chosen in Settings, then the default, then every other one.
- Contact info shows the phone number behind a privacy ID when WhatsApp has shared it with your account.
- On Linux, scheduled messages and imported sticker packs survive logging out.
- Forwarded messages appear in the target chat at once instead of after the next sync.

**New**
- **24 themes**, including Velo Original (still the default), AMOLED Black and Crimson, One Dark Pro, Dracula, Catppuccin, Nord, Gruvbox, Rosé Pine, GitHub, Monokai, Solarized, Midnight Blue and a Discord-inspired theme. Every one meets the same contrast rules, and the gallery filters by Dark and Light.
- **Command palette** (Ctrl+Shift+P): chats, settings, themes, Focus and Ghost mode.
- **Velo Labs**, replacing Plugins, one click away in the sidebar. A searchable dashboard of modules under an *Experimental* notice:
  - **Ghost mode:** hide blue ticks (optionally sent once you reply), hide typing, **hide online status** and **freeze last seen**, permanently or for 30 minutes, 1 hour or 8 hours.
  - **View deleted content:** messages and statuses others delete for everyone stay readable, marked ⊘ Deleted.
  - **Focus mode** and **quiet hours**, with chats allowed through.
  - **Pin in Velo:** unlimited local pins.
  - **Hidden chats**, with an optional PIN.
  - **Hide call buttons.**
  - **Messaging+** and **Automation** dashboards.
- Velo now shows you online while its window is in focus, as WhatsApp Web does. Hide online status in Labs turns this off.
- **Voice changer:** Robot, Deep, Chipmunk, Echo, Slow, Fast, Underwater or Helium, chosen in the recording strip.
- **Quick replies:** type `/busy` and a space.
- **Remind me** on any message.
- **Recurring** scheduled messages: daily, weekly or monthly.
- **Media hub:** photos, videos and stickers from every chat, with previews, categories, date headings and three thumbnail sizes.
- Contact info shows the newest media.
- **Personal** chat filter.
- Voice-note speeds **1×, 1.25×, 1.5×, 1.75×, 2× and 2.5×**, remembered between sessions.
- **हिन्दी** interface.
- **Mac app** for Apple Silicon.

## 1.4.0

- New attach menu with Camera, Audio, Contact, Poll and New sticker.
- Photo editing before sending: rotate, crop, and Standard or HD.
- Scheduled messages, Sticker Hub, and one-click Save to Downloads.
- Linux packages with in-app updates.

## 1.3.x

- In-app updates on Windows; Message info; 60 built-in stickers; a new sidebar; clean ringtones; communities organised like WhatsApp; a redesigned Calls screen; motion levels.

## 1.2 and earlier

- Message anyone from a group, reactions that pop, 16 wallpapers, file tabs, a taskbar unread badge, notifications with the Velo logo, HD video calls, and search for any file by name.
