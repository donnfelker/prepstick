=====================================================================

                         P R E P   S T I C K

           Private, offline AI chat and reference library

=====================================================================

Nothing gets installed on your computer. Prep Stick runs from this
stick, works with no internet, and keeps your chats on the stick.

Keep the stick plugged in while you use it.


---------------------------------------------------------------------
  WINDOWS  (Windows 10 or 11)
---------------------------------------------------------------------

  1. Open the stick in File Explorer.
  2. Double-click   Start Prep Stick.exe
  3. A page opens in your web browser and shows "Starting Prep
     Stick" while the model loads. When it shows "Ask a question",
     you can start chatting.


---------------------------------------------------------------------
  MAC  (macOS 13.3 Ventura or newer)
---------------------------------------------------------------------

  1. Open the stick in Finder.
  2. Double-click   Prep Stick
  3. A page opens in your web browser and shows "Starting Prep
     Stick" while the model loads. When it shows "Ask a question",
     you can start chatting.


---------------------------------------------------------------------
  LINUX  (64-bit Intel or AMD computers)
---------------------------------------------------------------------

  1. Open the stick in your file manager.
  2. Double-click   start-linux.sh   and choose Run if asked.
  3. A page opens in your web browser and shows "Starting Prep
     Stick" while the model loads. When it shows "Ask a question",
     you can start chatting.

  If double-clicking opens the file as text instead, open a terminal
  and type (your stick's folder name may differ):

      bash /media/$USER/PREPSTICK/start-linux.sh

  The first start copies the program (about 140 MB) to
  ~/.cache/prepstick/ because many systems block programs from
  running straight off a USB stick. Your chats stay on the stick.


---------------------------------------------------------------------
  IF PREP STICK WILL NOT START
---------------------------------------------------------------------

  Some computers block programs that run from a USB stick, or are
  too old for Prep Stick. You can still read part of the library:

  1. Open the folder   Read Without the App   on the stick.
  2. Double-click   index.html   It opens in your web browser.

  It holds the Quick Topics with their articles and pictures, and the
  original guides as PDF files. It needs no internet and installs
  nothing. Search, chat, maps and the rest of the library need the
  Prep Stick app.


---------------------------------------------------------------------
  WHEN YOU ARE DONE
---------------------------------------------------------------------

  1. Click Quit in Prep Stick, or close its browser tab.
  2. Eject the stick before you pull it out:
       Windows: click the USB icon near the clock, then Eject.
       Mac:     drag the stick to the Trash, or press the eject
                button next to it in Finder.
       Linux:   click the eject button next to it in the file manager.


---------------------------------------------------------------------
  WHAT YOUR COMPUTER NEEDS
---------------------------------------------------------------------

  - 8 GB of memory (RAM) or more for chat.
    With 4 to 7 GB you can still search and read the library.
  - A USB port. USB 3 starts faster.
  - A web browser (Chrome, Edge, Firefox, or Safari).


---------------------------------------------------------------------
  USING PREP STICK ON A PHONE  (same Wi-Fi as the computer)
---------------------------------------------------------------------

  Phones can use Prep Stick over Wi-Fi while the computer runs it.
  It is off every time Prep Stick starts.

  1. On the computer, open Settings (the "..." menu), Phone access,
     and tick "Let phones on this Wi-Fi use Prep Stick".
  2. Scan the QR code with the phone's camera, or type the address
     shown into the phone's browser and enter the 6-digit code.
  3. To add Prep Stick to the phone's home screen: on iPhone, tap
     Share, then Add to Home Screen. On Android, open the Chrome
     menu, then Add to Home screen.

  The phone and the computer must be on the same network. Hotel,
  guest, and public Wi-Fi often keep devices apart, so it may not
  work there. A phone's own hotspot works: join it from the computer.
  Traffic on the Wi-Fi is not encrypted. Use it on a network you
  trust. Remove phones you no longer use in Settings, Phone access.

  The first time, the computer's firewall may ask about Prep Stick:

  Windows:
    A "Windows Security Alert" says the firewall blocked some
    features of Prep Stick. Tick "Private networks", leave "Public
    networks" unticked, then click "Allow access". If you clicked
    Cancel before: Windows Security, Firewall & network protection,
    Allow an app through firewall, Change settings, then tick
    Private for Prep Stick. If your Wi-Fi is set to Public, phones
    cannot connect: Settings, Network & internet, Wi-Fi, your
    network, and choose Private network.

  Mac:
    A box asks: Do you want the application "prepstick" to accept
    incoming network connections? Click Allow. If you clicked Deny
    before: System Settings, Network, Firewall, Options, find
    prepstick, and set it to "Allow incoming connections".

  Linux:
    Most desktops have no firewall turned on. If yours does, allow
    the port shown in Settings (usually 47474) for this session:
       ufw:        sudo ufw allow 47474/tcp
       firewalld:  sudo firewall-cmd --add-port=47474/tcp
    Remove the ufw rule afterwards with:
                   sudo ufw delete allow 47474/tcp


---------------------------------------------------------------------
  IMPORTANT
---------------------------------------------------------------------

  Answers come from a small AI model and can be wrong. They are not
  medical, legal, or other professional advice. Check the sources
  Prep Stick shows with each answer.

  Licenses for the model, the engine, the library, and the maps are
  in the "licenses" and "library" folders on this stick.

=====================================================================
