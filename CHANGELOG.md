# Changelog

Every release, newest first. The full notes, with downloads, are on the
[releases page](https://github.com/Ruchin-Audichya/velo/releases).

## [2.0.0](https://github.com/Ruchin-Audichya/velo/releases/tag/v2.0.0) · Twelve Grape · 1 January 2027

Faster underneath. More refined everywhere. Velo goes from 1.8 to 2.0.

### New

- Snow, from 5 December to 5 January. It falls behind your messages for twenty seconds when you open Velo, settles on the message box, and on Windows it falls on the taskbar too. Click the snowflake at the top for more, or switch it off in Settings → Appearance. It stays away during calls, in full screen apps, in battery saver and with reduced motion.
- Settings are a place of their own, with pages, a search that finds every switch, and a list of the keyboard shortcuts. (#157)
- Velo speaks ten languages: English, Portuguese, Hindi, and now Arabic, French, Italian, Spanish, German, Japanese and Chinese. It follows your computer's language, or you choose one. In Arabic the whole window reads from the right. The new languages are drafts: the main screens are translated, rarer texts are still in English, and each one needs a native speaker. Arabic is already complete, translated and reviewed by @moamen-ui. Bengali has a first part, by @hamim7xa-eng. (#152, #126, #164, #170)
- Read a voice message as text. It is written out on your computer with the voice typing model, and nothing is sent away. You ask for it, message by message.
- A new message menu: reactions on top, then reply, copy, edit and forward, and the rest below. Emoji, GIFs and stickers share one panel with a search by mood. (#44, #139)
- A message that was passed on says so: "Forwarded", or "Forwarded many times" once it has been through at least five chats.
- Make stickers from your own pictures: whole, rounded or a circle, moved and zoomed as you like. (#139)
- Four message chimes made for Velo, with a volume and a preview. Groups have a lower one.
- On a Mac, the menu bar shows Velo's logo instead of a coloured dot. Thanks to @SVz for asking. (#136)
- Settings → About has a Buy me a coffee button beside the other ways to support Velo. Every feature stays free.
- A problem report you can switch on. It counts things like lost connections and messages that did not send. It never holds messages, names, numbers or files, it stays on your computer, and Velo never sends it.
- Velo keeps itself up to date. A new version arrives in the background and is checked against its published checksum. On Windows, a Velo installed with Setup puts it in after you close the window and carries on in the tray. On Linux it waits for your click, because installing needs your password there. You can pause a download, and one switch in Settings, Updates leaves it all to you.
- Answer a group's message in private, from its menu. The quote says which group it is from. Thanks to @wachi35676. (#149)
- Forward by picking the pictures of your chats, and from any of your accounts. Thanks to @wachi35676. (#148)
- While Velo is in front, new messages from other chats can wait as cards at the top. Turn it on in Settings → Velo Labs. Thanks to @wachi35676. (#137)
- The chat filters are icons in one line. Thanks to @wachi35676. (#144)

### Calls

- Calls keep their sound on a weak connection. When WhatsApp lowers the sound quality to save data, Velo could not play what arrived, so the voice cut out. In a test with that kind of sound, all of it was silent before and none of it is now. A lost piece of a video call is repaired where it can be. Thanks to @wachi35676. (#142)
- Velo says so when a call has trouble: nothing arrives, their sound comes in pieces, or yours is lost on the way. Thanks to @wachi35676. (#133)
- Video calls show a bigger picture that reaches the edges. Your own picture is larger and mirrored on your screen only. Click it to swap the two, and double-click the call to fill the window. Velo says when their camera is off or their video has stopped.
- A call you place says "calling" until their phone rings, and you hear a soft tone while it does. Thanks to @wachi35676. (#130)
- When a call cannot be placed, Velo says why instead of only closing the call.
- With Velo's own notifications on Windows, a Velo Labs switch, a call has a card with the caller's picture. You can answer, decline or send a message from it. Thanks to @wachi35676. (#134)
- Those notifications also come for your other accounts, and a reply goes out from the right one. Thanks to @wachi35676. (#128)

### Fixed

- One item that could not be saved no longer stops everything after it. It could leave Velo unable to save new messages, and then unable to send any, with "writer queue full". Velo now gives up that one item, keeps the rest and carries on. (#143, and perhaps #38)
- If Velo's search index is damaged, for example after a power cut, Velo builds it again from your messages. Before, that alone kept every new message from being saved, in every chat, even after a new installation. (perhaps #143 and #38)
- While a large sync is running, your own messages have room of their own and still go out. (#143)
- On Windows, a picture you copy can be pasted into Paint, Word and other programs that only take a bitmap. Thanks to @yugdabgar21 for the report. (#181)
- On Linux without a font for Hindi, Velo brings its own. Hindi is no longer empty boxes, and a long draft no longer makes every key slow. Thanks to @agustux and @Trippy3 for measuring it. (#118)
- The connecting screen drew the whole window again on every refresh of the screen. It no longer does, and uses much less of the processor.
- A tall photo stays inside the window when you open it.
- The snow falls for its full twenty seconds. It stood still halfway, and each flurry took a little more memory.
- An assistant started with `velo-cli mcp --serve --read-only` could still send. Read-only and the account you choose now hold for it too. Thanks to @isMeeet. (#166)
- On a Mac, Command-M minimizes the window, Command-Q closes it and Command-H hides it, and all three are in the menu bar. The background service no longer misses a request to stop when Velo's window started it. That could leave it running and block an update. Nobody has tried these on a Mac yet. Thanks to @issa12sharabash-rgb. (#162, #163)
- Velo connects to WhatsApp again with its new WhatsApp library. A part it needs for a secure connection was left out while 2.0 was being made, so it stayed on "Connecting". There is now a check for it on Windows, macOS and Linux. Thanks to @yugdabgar21 for finding it and fixing it. (#172)
- With several accounts:
  - The number on the taskbar counts your other accounts too. (#179)
  - A chat you read stays read after you change the account. (#187)
  - A call that comes while you change the account still shows its card. (#196)
- With read receipts hidden in Velo Labs, playing a voice note no longer tells the sender. (#183)
- Velo knows more often which voice notes you have already played, in groups and on your phone. (#176)
- The message menu offers only the reactions and replies that the chat takes. A reaction that did not go out from a notification is taken back. (#185, #197)
- The snow on the taskbar keeps Velo's own time, and the button for the history that was kept has its normal width again. (#175, #184) Thanks to @wachi35676 for these and the ones above, from #175 on.
- Two lines of the log could hold a full chat address. They no longer do.
- Velo Wrapped writes Hindi names properly. Letters lay on top of each other or came in the wrong order. Thanks again to @yugdabgar21, who made Wrapped.

### Underneath

- Velo is built on GPUI Kit 1.2.0 and GPUI Fast 0.1.25. Thanks to @EggFine. (#135)
- The WhatsApp library is now whatsapp-rust 0.9.0, by João Lucas de Oliveira Lopes and contributors. It brings fixes for reconnecting, syncing and sending. An existing message store opens with it, tested on one made by 1.8.1.
- The list of third-party licences now covers the Linux and Mac packages too, not only Windows.
- The building guide has the right command and paths. Thanks to @drdixit, whose first change to Velo this is. (#159)
- Update the window and the background service together. The IPC protocol is now version 72.

## [1.8.2](https://github.com/Ruchin-Audichya/velo/releases/tag/v1.8.2) · 30 December 2026 UTC

- It snows in Velo from 5 December to 5 January. Snow falls behind your messages for twenty seconds when you open Velo, and settles on the message box. On Windows it falls on the taskbar too, and you can click straight through it. Click the snowflake at the top for more, or switch it off in Settings → Appearance. It stays away during calls, in full screen apps, in battery saver and with reduced motion.
- One item that could not be saved no longer stops everything after it. It could leave Velo unable to send any message, with "writer queue full". Velo now gives up that one item, keeps the rest and carries on. (#143)
- While a large sync is running, your own messages have room of their own and still go out. (#143)

## [1.8.1](https://github.com/Ruchin-Audichya/velo/releases/tag/v1.8.1) · 29 December 2026 UTC

- New features that few real accounts have tried are in Settings → Velo Labs, under "New in 1.8.1". They are off until you turn on Labs and the feature:
  - Several WhatsApp accounts in one window: add, switch, rename and remove them, or see all their chats together. Thanks to @wachi35676. (#62, #42)
  - Votes cast in a poll before Velo knew it, asked for from your phone. Thanks to @wachi35676. (#93)
  - Reactions with a sticker. Thanks to @wachi35676. (#95)
  - Writing a reply under a community's announcement. (#37)
  - Replying to a status, and liking it. (#44)
  - Blocking somebody from Contact info. Unblocking is always there.
  - On Windows, notifications you can answer and react from. Thanks to @wachi35676. (#120)
- Replies to a community's announcement stay under it. A post with replies has a button with their number, which opens a panel to read them. A tagged group shows its name. (#37)
- Save the photo, video or sound of a status while you watch it. A reply that answers a status says so. (#44)
- Velo no longer gets stuck on "Can't reach WhatsApp" after you scan the QR code. A large first sync could restart the connection again and again. Contacts beyond the first few hundred in that sync are no longer missed either. Thanks to @MYSTYX7 for finding the cause. (#132)
- On Windows, the desktop shortcut appears when OneDrive or a policy keeps your desktop in another folder. Thanks to @MYSTYX7 for the report.
- A message in the phone's history that cannot be stored is left out. Before, one of them could stop everything after it from being saved. Reported cases of messages not syncing may have had this cause. (#38)
- Files show their first page, and files sent together share a block. Pictures and files you add wait at the message box, where each picture can be turned and cropped, and a tall one stays inside its tile. Videos open large, with controls, and a video you send carries its first picture. Thanks to @wachi35676. (#104, #115, #116, #121, #131)
- React with any emoji, and choose the quick reactions. Type `:` and a name to find an emoji. The newest emoji are no longer empty boxes on Windows. Thanks to @wachi35676. (#95, #114, #119)
- Votes in a poll show at once, and Velo says when one does not go out. Thanks to @wachi35676. (#93)
- A smaller message menu, two small icons beside a message, a bubble for whoever is typing, and Tab to take a name while tagging. Thanks to @wachi35676. (#105, #111, #113, #117)
- Chats scroll smoothly and are no longer drawn again on every frame. The button back down counts new messages only, and the floating date no longer covers the unread label. Thanks to @wachi35676. (#103, #107, #129)
- The window opens where it was left, on any screen, and the chat list keeps its width. On Windows it can open at sign-in. Thanks to @wachi35676. (#100, #101, #102)
- The number on the Windows taskbar is easier to read and leaves out muted chats. Thanks to @wachi35676. (#108, #109)
- Velo Wrapped looks back on your year, from the chats on this computer, between 24 December and 7 January. Thanks to @yugdabgar21. (#110)
- Open chats, calls and status from the tray, and get notifications on Linux with the window closed. (#12)
- Tests now guard the end of a group call. Thanks to @bimapopo345. (#122, #41)
- Search GIPHY from the message box in builds that carry a key for it. Your own GIFs work without one.
- When a media connection drops during setup, Velo waits for it and tries once more. Repeated errors share one notice.
- Update the window and the background service together. The IPC protocol is now version 67.

## [1.8.0](https://github.com/Ruchin-Audichya/velo/releases/tag/v1.8.0) · 27 December 2026 UTC

- Invite links use stricter route matching, the macOS Apple Event direct object and explicit deadlines for previews and joins. The window wakes when a link arrives instead of polling every 700 ms. Follow-up to #29.
- Channel operations check for a newsletter address. Channel preview and history timeouts use the shared desktop and browser timer.
- Windows unattended setup leaves startup and desktop shortcut preferences alone. Delayed removal no longer recursively deletes the installation directory.
- Missing link pictures now have a separate 256-entry cache bound. See [measurements](docs/benchmarks.md).
- Update the window and daemon together. The IPC protocol is now version 59.

- Status rings show up to 24 segments. The viewer shows the exact position in a series and supports all four arrow keys. (#44)
- Recent and Favourites in the sticker picker use loaded chat media. Hidden chats and Status posts stay out of these shelves. The picker skips tile animations when motion is reduced. (#44)
- Choose up to five chats and forward selected messages with an optional note. Check the message and chat counts before sending. Thanks to @yugdabgar21. (#98)
- An @ marks unread mentions and replies in groups. Thanks to @wachi35676. (#94)
- The chat list fills narrow windows and shows document names and call icons. Quick search fits short windows, and the scrollbar stops above the composer. (#76, #81, #82, #84, #85)
- Select messages in the chat header. Long notices wrap and can be dismissed. Dialogs and settings use consistent spacing. (#80, #83, #86, #87, #88)
- Quoted replies highlight their original message. The floating date avoids the date divider, and the jump button stays clear of read receipts. (#90, #91, #92)
- One to three emoji appear larger. Photos and videos have even borders, and group pictures stay visible while scrolling. (#74, #75, #97)
- Multi-word mentions keep their full highlight. Polls can be sent with multiple answers. (#78, #79)
- Velo follows the phone’s archive settings and can load larger link preview images from WhatsApp. (#89, #96)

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
- Handle group call cancellation to stop stale ringing. (#41)
- Added tap-to-play handling for sound stickers. (#39)
- Close a chat from its menu. (#49)
- The emoji picker fills its width. (#44)
- Updates show their download progress and can be cancelled. Thanks to @yugdabgar21. (#40)
- Windows packaging checks the executables for direct Visual C++ redistributable imports.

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
