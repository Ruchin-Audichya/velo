# Changelog

Every release, newest first. The full notes, with downloads, are on the
[releases page](https://github.com/Ruchin-Audichya/velo/releases).

## 1.7.3

- Voice typing. Press the new icon beside the message box and speak, and your words appear as you say them. Press Enter to finish, read it over, then send. Escape takes the words back.
- Your voice is turned into text on your own computer and is not sent anywhere. The first use downloads a voice model of about 560 MB. Pick your language there or in Settings → Audio & video, where you can also remove the model.
- Voice typing uses up to about 1 GB of memory while you speak, half of which your system can take back when it needs it, and none when you don't. On Intel and AMD it needs a processor from about 2015 or later.
- Locations people send you show as a card with the place, its address and an "Open in maps" button that opens your browser.
- Links show a preview with the page's title, description and picture. When you type a link, Velo opens that site to make the preview, and you can send without it or turn previews off in Settings → Privacy. Links you receive are never opened for this.
- Photos sent together show as one album. Click a photo to view it full size and step through the rest.
- Double-click the space beside a message to reply to it. Thanks to @ok-rupesh. (#51)
- Photos, videos and files can save by themselves. Choose which in Settings → Storage & media. All of it is off until you turn it on. Thanks to @ok-rupesh. (#51)
- Stickers are smaller and sit in the chat without a bubble. Thanks to @ok-rupesh. (#51)
- Message info shows who has seen a message, and when. (#55)
- See who reacted. Emoji are larger, with small pictures of the people beside them, and the message menu opens the full list. Thanks to @wachi35676. (#68)
- Polls show their results, who voted for what, and let you pick more than one answer where the poll allows it. Votes are still there after a restart. Thanks to @wachi35676. (#70)
- People in a group have their picture beside their messages, in the member list and when you mention someone. Thanks to @wachi35676. (#72)
- Messages one person sends in a row read as one group. Thanks to @wachi35676. (#67)
- The quote in a reply has its coloured bar and lines up with the message. Thanks to @wachi35676. (#65)
- In a group, ticks turn blue once everyone has read the message, as in WhatsApp. Before, the first person was enough. Thanks to @wachi35676. (#69)
- Four hand-drawn doodle wallpapers, in three sizes. Thanks to @wachi35676. (#64)
- Any theme can have a see-through window on Windows, macOS and KDE. It is off by default. Thanks to @wachi35676. (#66)
- The accent colour can follow the one you chose in Windows or macOS. Thanks to @wachi35676. (#63)
- A new Labs switch shows whether a message was sent from Android, an Apple device or a computer. It can be wrong, so it is off by default. Thanks to @wachi35676. (#71)
- Group calls stop ringing once they are over. (#41)
- Sound stickers play when you tap them. (#39)
- Close a chat from its menu. (#49)
- The emoji picker fills its width. (#44)
- Updates show their download progress and can be cancelled. Thanks to @yugdabgar21. (#40)
- On Windows, Velo starts on a PC that has never had Microsoft's Visual C++ runtime installed. Before, it stopped with "VCRUNTIME140.dll was not found".

## 1.7.2

- In a call, a brief audio glitch no longer switches your microphone off for the rest of the call. The other person kept talking but couldn't hear you. If a headset is unplugged, Velo moves to another device and the call carries on.
- New call screen. Camera, microphone, speaker and end call sit in one row, in voice and video calls. Choose your microphone and speaker while it rings or during the call, and test the speaker from the same menu.
- Bars show what your microphone picks up. If it stays silent, Velo tells you the other person can't hear you and offers another microphone.
- Arabic, Hebrew and other right-to-left messages read in the right order, including long messages, numbers, links and messages mixed with English. Thanks to @martinwassimx and @eueuz for reporting it. (#28, #33, #34)
- Mention people in a group as you type @, or everyone with @all. Mentions reach people as real WhatsApp mentions. Thanks to @yugdabgar21. (#35)
- Open WhatsApp group and channel invite links in Velo, and see groups and channels you join or leave on your phone. Thanks to @yugdabgar21. (#29)
- Channels you follow stay in the sidebar when WhatsApp briefly answers with an empty list.
- A voice note no longer stops at a brief audio glitch.

## 1.7.1

- People you haven't saved show their phone number instead of "Unknown contact" or "Unknown member" in chats, replies, member lists and message info. A number WhatsApp hides from you stays hidden. (#26)
- Match your system's light or dark mode, with a theme you pick for each. Thanks to @Zureor. (#30)
- Read and delivered ticks are easier to tell apart in every theme. Thanks to @yugdabgar21. (#22)
- On macOS, the menu-bar icon responds to left and right clicks, and Velo opens in front of other apps. Thanks to @SVz. (#27)
- Open a PDF in a native reader. Scroll, zoom, search, copy text, jump to a page with Ctrl+G or Command+G, and save a copy.
- Pick from the full Unicode emoji set, including skin tones and flags. Search works in English, Hindi, Portuguese and Hinglish. The reaction picker uses the same list.
- Open a chat on the unread divider, jump back with a count, mention someone in a group with @, and react from a chip on the message.
- React from the message menu. Links stay in the message, with one keyboard-accessible actions button.
- Play a video in the chat at a larger inline size. Pause, resume and replay reuse the file already downloaded.
- Follow a channel with its `@newsletter` address, read subscriber count and description, and unfollow from Channel info. Channel posts show reaction totals. Discovery, drafts and scheduling stay unavailable because this client has no backend for them.

## 1.7.0

- Browse photos, videos and stickers by date in Gallery. Filter by chat, caption or file name and save from the tile.
- Use the thumbnail strip or arrow keys to move between photos. Press F to hide the controls, scroll to zoom, drag to pan and press Escape to close.
- Downloads shows file sizes, storage by category and progress for active saves. Pause save stops the local save. A shared download may continue in the background. Resume save requests the file again and can reuse cached data.
- Select text across messages and choose Copy selection. New messages and reactions animate, and typing dots follow your motion settings.
- Search chats as you type, try six new wallpapers and use the rounded composer.
- Velo reuses message layouts when cached photos arrive and uses smaller textures for large JPEG previews. Opening a photo keeps its original resolution.

## 1.6.1

- Quitting from the tray closes the window. Status views and mute choices sync with your phone. Groups and channels wait for posting permission before showing the composer.
- Choose from ten new offline wallpapers. Liquid Glass extends the artwork across the window while keeping controls readable. Theme, accent and wallpaper choices save immediately.
- Record voice notes in a floating panel with a live waveform and nine voice options. The effect is applied when you send.
- Hover over the microphone or select its arrow to change input devices during voice and video calls.
- Copy documents from chat and paste them into apps that accept files. Windows can now put files and captions on the clipboard together.

## 1.6.0

- Added Liquid Glass and Liquid Clear in light and dark, Mirror Glass, Blue Tide and Golden Coast wallpapers, and independent message sizing. Windows desktop transparency depends on system effects. Plain wallpaper disables glass.
- Added spring transitions for panels, messages and menus, with reduced motion support.
- Stream large desktop documents up to 2 GB, including APK files. Track transfer stages and save to Downloads or another folder. Upload progress measures bytes read locally. Delivery is confirmed separately.
- Find group members, review roles and manage supported group settings and invitations. Live group administration still needs a controlled account check.
- Use Ctrl+O to attach a document and filter the command palette by chats, unread chats or actions.
- Added a localized release card and daily update checks on Windows and Linux. Installation still requires confirmation.
- Known limitations include incorrect ordering of some mixed-direction text on Windows, experimental calls and no automatic macOS installer.

## 1.5.2

### Attachments

- Paste copied files without leaving their paths in the message box. Your existing text draft stays intact.
- Review file sizes, remove individual items and add an optional caption before sending. The caption goes with the first remaining item.
- Track each file in the chat. The ring shows activity while the label identifies the current step. Cancel before sending begins or retry a failed item. If delivery is uncertain, check the chat before sending again.
- The selection limit remains 64 MiB. Pending uploads are kept in memory only.

### Chats and appearance

- React from the message menu, select multiple messages, star messages and choose how long to pin a message.
- Press Escape to leave a chat after dismissing open controls. Velo remembers the desktop window state.
- Save favourite themes and revisit the five most recently applied themes.
- More Hindi and Portuguese text in Labs and attachment controls.

Thanks to Yug Dabgar for the chat, window and Windows build improvements in #10, #11, #17 and #18.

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
