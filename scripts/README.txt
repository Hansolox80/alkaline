alkaline, portable version

HOW TO USE
1. Extract the whole folder to wherever you like: a USB stick, your Documents, another drive.
2. Open alkaline.exe. There is nothing to install.

The first time, Windows may show "Windows protected your PC", because the app doesn't have a paid digital signature yet.
Click "More info" and then "Run anyway".

The Setup Wizard opens on the first run of this folder, even on a PC that already has alkaline installed: language (English
or Brazilian Portuguese), theme, units, permissions and components. Finish it or skip it, and it doesn't open again. To run
it again: Settings > General & Appearance.

Only one alkaline can be open at a time. If another copy is open, for example the installed one next to the clock, this one
asks whether to close it.

FULL MODE
alkaline works without Administrator. Some features, such as the FPS meter and the graphics card settings, need it: use the
"Unlock Full Mode" button inside the app.

YOUR DATA
Settings and histories stay in the "data" folder that alkaline creates next to alkaline.exe, and go wherever this folder
goes. Each PC has its own histories inside it. Nothing goes to the internet unless you click something that needs it.

Three things stay on the PC, outside this folder:
- %APPDATA%\alkaline: the list of what alkaline changed in Windows, which is what undoes it. Only created if you change
  something.
- %LOCALAPPDATA%\alkaline: the AI engine (llama.cpp), if you install it.
- %LOCALAPPDATA%\app.alkaline.desktop: temporary files of WebView2, which draws the window, and the last options chosen
  in the tests, such as how long each one takes.

To use the same settings and histories as an installed alkaline, delete the file portable.txt. The same happens by itself
when this folder can't be written, such as on a CD.

TO REMOVE IT
1. In Tools & Optimization > Restore, use "Restore original state" if you want to undo the changes made to Windows.
2. If you turned it on, turn off "Open with Windows" in Settings > Permissions & Startup.
3. Exit from the icon next to the clock, and delete this folder and the three above.

The licenses of the components are in LICENSES.txt.
