// NoxtiCord — lanceur pour Discord Phoenix (client natif Rust de Discord).
//
// Phoenix n'a ni Electron, ni app.asar, ni runtime JavaScript : l'ancien
// payload JS est retiré. NoxtiCord s'y injecte en NATIF :
//
//   1. CreateProcess(Discord.exe, CREATE_SUSPENDED) ;
//   2. VirtualAllocEx + WriteProcessMemory du chemin de noxticord.dll ;
//   3. QueueUserAPC(LoadLibraryW, thread principal) — l'APC est servi au
//      premier retour en user mode, donc AVANT le code de Discord ;
//   4. ResumeThread : Phoenix démarre avec le loader chargé.
//
// (Le .exe Phoenix ne résout ses imports que depuis System32 — DépendentLoadFlags
//  0x800 — donc déposer une DLL à côté ne marche pas : d'où l'injection.)
//
// Modes :
//   (sans argument)  = interface graphique (Installer / Lancer / Desinstaller)
//   --launch         = injection + attente, sans fenetre
//   --install        = installe (DLL embarquee) + raccourci, sans fenetre
//   --uninstall      = retire l'installation
//   --status         = etat sur la sortie standard
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace NoxtiCord
{
    // ------------------------------------------------------------- chemins ---
    static class Paths
    {
        public static readonly string NoxDir =
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Noxticord");
        public static readonly string Dll = Path.Combine(NoxDir, "noxticord.dll");
        public static readonly string Exe = Path.Combine(NoxDir, "noxtcord.exe");
        public static readonly string LauncherLog = Path.Combine(NoxDir, "launcher.log");
        public static readonly string LoaderLog = Path.Combine(NoxDir, "loader.log");
        public static readonly string InstallJson = Path.Combine(NoxDir, "install.json");
        public static readonly string SettingsDir = Path.Combine(NoxDir, "settings");
        public static readonly string ThemesDir = Path.Combine(NoxDir, "themes");
        public static readonly string Shortcut = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            @"Microsoft\Windows\Start Menu\Programs\NoxtiCord (Phoenix).lnk");
    }

    // ------------------------------------------------- detection Phoenix -----
    sealed class PhoenixInstall
    {
        public string Dir;
        public string Exe;
        public string Channel;
        public string Version;

        public override string ToString()
        {
            return Channel + " " + Version;
        }
    }

    static class Phoenix
    {
        static readonly string[] Markers = { "discord-packaging.json", "discord_media.exe" };
        static readonly string[] ClientNames =
            { "Discord.exe", "DiscordDevelopment.exe", "DiscordCanary.exe", "DiscordPTB.exe" };

        public static List<PhoenixInstall> Detect()
        {
            var res = new List<PhoenixInstall>();
            string la = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            string[] roots;
            try { roots = Directory.GetDirectories(la, "Discord*"); }
            catch { return res; }

            foreach (string root in roots)
            {
                string rootName = Path.GetFileName(root);
                var candidates = new List<string>();
                if (string.Equals(rootName, "DiscordPhoenix", StringComparison.OrdinalIgnoreCase))
                    candidates.Add(Path.Combine(root, "app"));
                try
                {
                    foreach (string d in Directory.GetDirectories(root, "phoenix-*"))
                        candidates.Add(d);
                }
                catch { }

                foreach (string dir in candidates)
                {
                    if (!IsPhoenixDir(dir)) continue;
                    string exe = PhoenixExe(dir);
                    if (exe == null) continue;
                    string leaf = Path.GetFileName(dir);
                    string ver = leaf.StartsWith("phoenix-", StringComparison.OrdinalIgnoreCase)
                        ? leaf.Substring("phoenix-".Length) : "local";
                    res.Add(new PhoenixInstall
                    {
                        Dir = dir,
                        Exe = exe,
                        Version = ver,
                        Channel = ChannelOf(rootName)
                    });
                }
            }
            res.Sort(delegate(PhoenixInstall a, PhoenixInstall b)
            {
                return string.Compare(b.Version, a.Version, StringComparison.Ordinal);
            });
            return res;
        }

        public static PhoenixInstall First()
        {
            List<PhoenixInstall> l = Detect();
            return l.Count > 0 ? l[0] : null;
        }

        static string ChannelOf(string rootName)
        {
            string n = rootName.ToLowerInvariant();
            if (n == "discordphoenix") return "stable";
            if (n.Contains("canary")) return "canary";
            if (n.Contains("ptb")) return "ptb";
            if (n.Contains("development")) return "dev";
            return "stable";
        }

        static bool IsPhoenixDir(string dir)
        {
            try
            {
                if (!Directory.Exists(dir)) return false;
                if (File.Exists(Path.Combine(dir, "Update.exe"))) return false;           // Electron
                if (File.Exists(Path.Combine(dir, "resources", "app.asar"))) return false; // Electron
                bool marker = false;
                foreach (string m in Markers)
                    if (File.Exists(Path.Combine(dir, m))) { marker = true; break; }
                return marker && PhoenixExe(dir) != null;
            }
            catch { return false; }
        }

        /// <summary>Exécutable Phoenix : celui du packaging, sinon un nom connu.</summary>
        static string PhoenixExe(string dir)
        {
            string pkg = Path.Combine(dir, "discord-packaging.json");
            if (File.Exists(pkg))
            {
                try
                {
                    string raw = File.ReadAllText(pkg);
                    string name = JsonString(raw, "runtime_executable");
                    if (name != null && name == Path.GetFileName(name))
                    {
                        string p = Path.Combine(dir, name);
                        if (File.Exists(p)) return p;
                    }
                }
                catch { }
            }
            foreach (string n in ClientNames)
            {
                string p = Path.Combine(dir, n);
                if (File.Exists(p)) return p;
            }
            return null;
        }

        /// <summary>Valeur d'une clé JSON simple ("cle": "valeur") — sans dépendance.</summary>
        static string JsonString(string raw, string key)
        {
            string needle = "\"" + key + "\"";
            int i = raw.IndexOf(needle, StringComparison.Ordinal);
            if (i < 0) return null;
            int c = raw.IndexOf(':', i + needle.Length);
            if (c < 0) return null;
            int q1 = raw.IndexOf('"', c + 1);
            if (q1 < 0) return null;
            int q2 = raw.IndexOf('"', q1 + 1);
            if (q2 < 0) return null;
            return raw.Substring(q1 + 1, q2 - q1 - 1);
        }

        /// <summary>Présence d'un Discord Electron classique (non supporté).</summary>
        public static bool HasElectron()
        {
            string la = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            string[] roots;
            try { roots = Directory.GetDirectories(la, "Discord*"); }
            catch { return false; }
            foreach (string root in roots)
            {
                string[] apps;
                try { apps = Directory.GetDirectories(root, "app-*"); }
                catch { continue; }
                foreach (string a in apps)
                    if (File.Exists(Path.Combine(a, "resources", "app.asar"))) return true;
            }
            return false;
        }

        public static bool IsRunning(PhoenixInstall p)
        {
            string name = Path.GetFileNameWithoutExtension(p.Exe);
            try
            {
                foreach (Process pr in Process.GetProcessesByName(name))
                {
                    try
                    {
                        // Même nom ≠ même process : l'Electron Discord partage
                        // ces noms. On compare le chemin complet.
                        if (string.Equals(pr.MainModule.FileName, p.Exe, StringComparison.OrdinalIgnoreCase))
                            return true;
                    }
                    catch
                    {
                        // Accès refusé : on ne devine pas, on continue.
                    }
                    finally { pr.Dispose(); }
                }
            }
            catch { }
            return false;
        }
    }

    // ---------------------------------------------------------- injection ----
    static class Injector
    {
        const uint CREATE_SUSPENDED = 0x00000004;
        const uint MEM_COMMIT = 0x00001000;
        const uint MEM_RESERVE = 0x00002000;
        const uint PAGE_READWRITE = 0x04;
        const uint INFINITE = 0xFFFFFFFF;

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct STARTUPINFO
        {
            public int cb;
            public string lpReserved;
            public string lpDesktop;
            public string lpTitle;
            public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute;
            public int dwFlags;
            public short wShowWindow, cbReserved2;
            public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct PROCESS_INFORMATION
        {
            public IntPtr hProcess;
            public IntPtr hThread;
            public int dwProcessId;
            public int dwThreadId;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool CreateProcessW(string lpApplicationName, string lpCommandLine,
            IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env,
            string currentDir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern uint QueueUserAPC(IntPtr pfnApc, IntPtr hThread, IntPtr dwData);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern IntPtr GetModuleHandleW(string name);

        [DllImport("kernel32.dll", CharSet = CharSet.Ansi, SetLastError = true)]
        static extern IntPtr GetProcAddress(IntPtr hModule, string name);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr VirtualAllocEx(IntPtr hProcess, IntPtr addr, UIntPtr size,
            uint type, uint protect);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool WriteProcessMemory(IntPtr hProcess, IntPtr addr, byte[] buf,
            int size, out IntPtr written);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr CreateRemoteThread(IntPtr hProcess, IntPtr attr, UIntPtr stack,
            IntPtr start, IntPtr param, uint flags, IntPtr id);

        [DllImport("kernel32.dll")]
        static extern uint ResumeThread(IntPtr hThread);

        [DllImport("kernel32.dll")]
        static extern uint WaitForSingleObject(IntPtr hHandle, uint ms);

        [DllImport("kernel32.dll")]
        static extern bool GetExitCodeProcess(IntPtr h, out uint code);

        [DllImport("kernel32.dll")]
        static extern bool CloseHandle(IntPtr h);

        /// <summary>
        /// Lance Phoenix en suspendu, injecte noxticord.dll (APC LoadLibraryW),
        /// reprend le processus et attend sa fin. Retourne son code de sortie.
        /// </summary>
        public static int Launch(PhoenixInstall p, string dllPath, Action<string> log)
        {
            if (!File.Exists(dllPath))
                throw new FileNotFoundException("Loader absent : " + dllPath);
            if (!File.Exists(p.Exe))
                throw new FileNotFoundException("Exécutable Phoenix absent : " + p.Exe);

            if (Phoenix.IsRunning(p))
                throw new InvalidOperationException(
                    "Discord Phoenix (" + p.Channel + ") est déjà ouvert.\n" +
                    "Fermez-le puis relancez NoxtiCord.");

            string cmd = "\"" + p.Exe + "\"";
            var si = new STARTUPINFO();
            si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
            PROCESS_INFORMATION pi;

            log("demarrage: " + p.Exe);
            if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false,
                    CREATE_SUSPENDED, IntPtr.Zero, p.Dir, ref si, out pi))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());

            try
            {
                // Chemin du DLL dans l'espace d'addressage du processus cible :
                // QueueUserAPC passe ce pointeur tel quel au APC.
                byte[] bytes = Encoding.Unicode.GetBytes(dllPath + "\0");
                IntPtr remote = VirtualAllocEx(pi.hProcess, IntPtr.Zero,
                    (UIntPtr)bytes.Length, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
                if (remote == IntPtr.Zero)
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),
                        "VirtualAllocEx a echoue");
                IntPtr written;
                if (!WriteProcessMemory(pi.hProcess, remote, bytes, bytes.Length, out written))
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),
                        "WriteProcessMemory a echoue");

                IntPtr pLoad = GetProcAddress(GetModuleHandleW("kernel32.dll"), "LoadLibraryW");
                if (pLoad == IntPtr.Zero)
                    throw new InvalidOperationException("LoadLibraryW introuvable");

                // APC servi au premier retour en user mode du thread principal :
                // le loader s'exécute avant le code de Discord.
                if (QueueUserAPC(pLoad, pi.hThread, remote) == 0)
                {
                    log("APC refuse (code " + Marshal.GetLastWin32Error() + ") : repli CreateRemoteThread");
                    IntPtr th = CreateRemoteThread(pi.hProcess, IntPtr.Zero, UIntPtr.Zero,
                        pLoad, remote, 0, IntPtr.Zero);
                    if (th == IntPtr.Zero)
                        throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),
                            "injection impossible");
                    CloseHandle(th);
                }
                else
                {
                    log("injection: APC LoadLibraryW en file d'attente");
                }

                ResumeThread(pi.hThread);
                log("phoenix repri (pid " + pi.dwProcessId + ")");

                WaitForSingleObject(pi.hProcess, INFINITE);
                uint code;
                GetExitCodeProcess(pi.hProcess, out code);
                log("phoenix termine (code " + code + ")");
                return (int)code;
            }
            finally
            {
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
            }
        }
    }

    // -------------------------------------------------------- installation ----
    static class Installer
    {
        public static bool IsInstalled
        {
            get { return File.Exists(Paths.Dll) && File.Exists(Paths.Exe); }
        }

        public static void Log(string msg)
        {
            try
            {
                Directory.CreateDirectory(Paths.NoxDir);
                File.AppendAllText(Paths.LauncherLog,
                    "[" + DateTime.UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ") + "] " + msg + "\r\n",
                    Encoding.UTF8);
            }
            catch { }
        }

        /// <summary>Installe : DLL embarquée extraite + copie du lanceur + raccourci.</summary>
        public static void Install(Action<string> log)
        {
            Directory.CreateDirectory(Paths.NoxDir);
            Directory.CreateDirectory(Paths.SettingsDir);
            Directory.CreateDirectory(Paths.ThemesDir);

            // 0. anciens parametres (version Electron) : settings/ et themes/
            //    repris tels quels, sans ecraser un fichier deja present.
            int migrated = MigrateLegacySettings();
            if (migrated > 0)
                log("parametres anterieurs migres: " + migrated + " fichier(s)");

            // 1. le loader : embarqué dans l'exe (ou déjà présent à côté).
            Stream res = Assembly.GetExecutingAssembly().GetManifestResourceStream("noxticord.dll");
            if (res != null)
            {
                using (res)
                {
                    try
                    {
                        using (var f = File.Create(Paths.Dll))
                        {
                            res.CopyTo(f);
                        }
                    }
                    catch (IOException)
                    {
                        throw new InvalidOperationException(
                            "noxticord.dll est verrouille : fermez Discord Phoenix puis reessayez.");
                    }
                }
                log("loader extrait -> " + Paths.Dll);
            }
            else if (!File.Exists(Paths.Dll))
            {
                // Build de dev : la DLL est dans bin\ à côté de la source.
                string dev = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "bin", "noxticord.dll");
                if (File.Exists(dev)) File.Copy(dev, Paths.Dll, true);
                else throw new FileNotFoundException("noxticord.dll introuvable (ressource absente)");
                log("loader copie (dev) -> " + Paths.Dll);
            }

            // 2. le lanceur lui-même, pour le raccourci.
            string self = Application.ExecutablePath;
            if (!string.Equals(self, Paths.Exe, StringComparison.OrdinalIgnoreCase))
            {
                File.Copy(self, Paths.Exe, true);
                log("lanceur copie -> " + Paths.Exe);
            }

            // 3. raccourci Demarrer.
            CreateShortcut();
            log("raccourci -> " + Paths.Shortcut);

            // 4. marqueur d'installation.
            var sb = new StringBuilder();
            sb.Append("{\"installedAt\":\"" + DateTime.UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ") + "\",\"phoenix\":[");
            List<PhoenixInstall> list = Phoenix.Detect();
            for (int i = 0; i < list.Count; i++)
            {
                if (i > 0) sb.Append(",");
                sb.Append("{\"channel\":\"" + list[i].Channel + "\",\"version\":\"" + list[i].Version +
                          "\",\"exe\":\"" + list[i].Exe.Replace("\\", "\\\\") + "\"}");
            }
            sb.Append("]}");
            File.WriteAllText(Paths.InstallJson, sb.ToString(), Encoding.UTF8);
            log("installe");
        }

        /// <summary>
        /// Anciens paramètres (version Electron, %APPDATA%\Noxticord) repris
        /// vers %LOCALAPPDATA%\Noxticord : settings/ et themes/ sont copiés
        /// sans jamais écraser un fichier déjà présent. Retourne le nombre de
        /// fichiers migrés.
        /// </summary>
        static int MigrateLegacySettings()
        {
            string legacy = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Noxticord");
            if (!Directory.Exists(legacy)) return 0;
            int n = 0;
            foreach (string sub in new string[] { "settings", "themes" })
            {
                string src = Path.Combine(legacy, sub);
                string dst = Path.Combine(Paths.NoxDir, sub);
                if (!Directory.Exists(src)) continue;
                foreach (string f in Directory.GetFiles(src))
                {
                    string name = Path.GetFileName(f);
                    if (name.IndexOf(".bak", StringComparison.OrdinalIgnoreCase) >= 0) continue;
                    string target = Path.Combine(dst, name);
                    if (File.Exists(target)) continue;
                    try { File.Copy(f, target); n++; }
                    catch { /* fichier verrouille : ignore */ }
                }
            }
            return n;
        }

        public static void Uninstall(Action<string> log)
        {
            if (File.Exists(Paths.Shortcut))
            {
                File.Delete(Paths.Shortcut);
                log("raccourci supprime");
            }
            foreach (string f in new string[] { Paths.Dll, Paths.Exe, Paths.InstallJson, Paths.LauncherLog })
            {
                try { if (File.Exists(f)) File.Delete(f); }
                catch (Exception e) { log("ignore: " + Path.GetFileName(f) + " (" + e.Message + ")"); }
            }
            // settings/ et themes/ conservés : données utilisateur.
            log("desinstalle (settings/ et themes/ conserves)");
        }

        static void CreateShortcut()
        {
            object sh = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            object lnk = sh.GetType().InvokeMember("CreateShortcut",
                BindingFlags.InvokeMethod, null, sh, new object[] { Paths.Shortcut });
            lnk.GetType().InvokeMember("TargetPath", BindingFlags.SetProperty, null, lnk,
                new object[] { Paths.Exe });
            lnk.GetType().InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, lnk,
                new object[] { Paths.NoxDir });
            lnk.GetType().InvokeMember("Description", BindingFlags.SetProperty, null, lnk,
                new object[] { "Discord Phoenix avec NoxtiCord" });
            lnk.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, lnk, null);
        }

        /// <summary>Dernière ligne du journal du loader (preuve d'injection).</summary>
        public static string LastLoaderLine()
        {
            try
            {
                if (!File.Exists(Paths.LoaderLog)) return null;
                string[] lines = File.ReadAllLines(Paths.LoaderLog, Encoding.UTF8);
                for (int i = lines.Length - 1; i >= 0; i--)
                    if (lines[i].Trim().Length > 0) return lines[i].Trim();
            }
            catch { }
            return null;
        }
    }

    // -------------------------------------------------------------- GUI ------
    sealed class LauncherForm : Form
    {
        readonly Label _title;
        readonly Label _statusPhoenix;
        readonly Label _statusInstall;
        readonly Label _statusLog;
        readonly TextBox _journal;
        readonly Button _btnInstall;
        readonly Button _btnLaunch;
        readonly Button _btnUninstall;
        readonly PhoenixInstall _first;

        static readonly Color Bg = Color.FromArgb(30, 31, 34);      // #1e1f22
        static readonly Color Card = Color.FromArgb(38, 39, 43);    // #26272b
        static readonly Color Accent = Color.FromArgb(88, 101, 242); // #5865f2
        static readonly Color Good = Color.FromArgb(35, 165, 90);
        static readonly Color Bad = Color.FromArgb(237, 66, 69);
        static readonly Color Fg = Color.FromArgb(219, 222, 225);
        static readonly Color Muted = Color.FromArgb(148, 155, 164);

        public LauncherForm()
        {
            Text = "NoxtiCord — Discord Phoenix";
            BackColor = Bg;
            Size = new Size(720, 560);
            MinimumSize = new Size(640, 480);
            StartPosition = FormStartPosition.CenterScreen;
            Font = new Font("Segoe UI", 9.5F);

            _first = Phoenix.First();

            _title = new Label();
            _title.Text = "NoxtiCord";
            _title.Font = new Font("Segoe UI", 16F, FontStyle.Bold);
            _title.ForeColor = Fg;
            _title.Location = new Point(24, 18);
            _title.AutoSize = true;
            Controls.Add(_title);

            var sub = new Label();
            sub.Text = "Injection native pour Discord Phoenix (client Rust officiel)";
            sub.ForeColor = Muted;
            sub.Location = new Point(26, 52);
            sub.AutoSize = true;
            Controls.Add(sub);

            // --- carte etat ---
            var card = new Panel();
            card.BackColor = Card;
            card.Location = new Point(24, 86);
            card.Size = new Size(ClientSize.Width - 48, 118);
            card.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            Controls.Add(card);

            _statusPhoenix = new Label();
            _statusPhoenix.Location = new Point(16, 14);
            _statusPhoenix.AutoSize = true;
            card.Controls.Add(_statusPhoenix);

            _statusInstall = new Label();
            _statusInstall.Location = new Point(16, 48);
            _statusInstall.AutoSize = true;
            card.Controls.Add(_statusInstall);

            _statusLog = new Label();
            _statusLog.Location = new Point(16, 82);
            _statusLog.AutoSize = true;
            _statusLog.MaximumSize = new Size(card.Width - 32, 0);
            card.Controls.Add(_statusLog);

            // --- boutons ---
            _btnInstall = new Button();
            _btnInstall.Text = "Installer";
            _btnInstall.Location = new Point(24, 220);
            _btnInstall.Size = new Size(200, 44);
            _btnInstall.FlatStyle = FlatStyle.Flat;
            _btnInstall.FlatAppearance.BorderColor = Color.FromArgb(70, 72, 77);
            _btnInstall.BackColor = Accent;
            _btnInstall.ForeColor = Color.White;
            _btnInstall.Cursor = Cursors.Hand;
            _btnInstall.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            _btnInstall.Click += OnInstall;
            Controls.Add(_btnInstall);

            _btnLaunch = new Button();
            _btnLaunch.Text = "Lancer Phoenix avec NoxtiCord";
            _btnLaunch.Location = new Point(240, 220);
            _btnLaunch.Size = new Size(300, 44);
            _btnLaunch.FlatStyle = FlatStyle.Flat;
            _btnLaunch.FlatAppearance.BorderColor = Color.FromArgb(70, 72, 77);
            _btnLaunch.BackColor = Color.FromArgb(52, 53, 59);
            _btnLaunch.ForeColor = Fg;
            _btnLaunch.Cursor = Cursors.Hand;
            _btnLaunch.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            _btnLaunch.Click += OnLaunch;
            Controls.Add(_btnLaunch);

            _btnUninstall = new Button();
            _btnUninstall.Text = "Désinstaller";
            _btnUninstall.Location = new Point(24, 276);
            _btnUninstall.Size = new Size(200, 36);
            _btnUninstall.FlatStyle = FlatStyle.Flat;
            _btnUninstall.FlatAppearance.BorderColor = Color.FromArgb(70, 72, 77);
            _btnUninstall.BackColor = Color.FromArgb(52, 53, 59);
            _btnUninstall.ForeColor = Muted;
            _btnUninstall.Cursor = Cursors.Hand;
            _btnUninstall.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            _btnUninstall.Click += OnUninstall;
            Controls.Add(_btnUninstall);

            // --- journal ---
            var jlab = new Label();
            jlab.Text = "Journal";
            jlab.ForeColor = Muted;
            jlab.Location = new Point(24, 326);
            jlab.AutoSize = true;
            Controls.Add(jlab);

            _journal = new TextBox();
            _journal.Multiline = true;
            _journal.ReadOnly = true;
            _journal.ScrollBars = ScrollBars.Vertical;
            _journal.BackColor = Card;
            _journal.ForeColor = Fg;
            _journal.BorderStyle = BorderStyle.None;
            _journal.Location = new Point(24, 350);
            _journal.Size = new Size(ClientSize.Width - 48, ClientSize.Height - 374);
            _journal.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            _journal.Font = new Font("Consolas", 9F);
            Controls.Add(_journal);

            RefreshStatus();
            if (_first == null)
                Journal(Phoenix.HasElectron()
                    ? "Un Discord Electron est installe, mais il n'est plus compatible (Phoenix requis)."
                    : "Aucune installation Discord Phoenix trouvee.");
            else
                Journal("Phoenix detecte: " + _first);
        }

        void Journal(string msg)
        {
            if (InvokeRequired)
            {
                BeginInvoke((MethodInvoker)delegate { Journal(msg); });
                return;
            }
            _journal.AppendText("[" + DateTime.Now.ToString("HH:mm:ss") + "] " + msg + "\r\n");
        }

        void RefreshStatus()
        {
            if (_first == null)
            {
                _statusPhoenix.Text = "Discord Phoenix : introuvable (Stable/Canary/PTB non supportes)";
                _statusPhoenix.ForeColor = Bad;
            }
            else
            {
                _statusPhoenix.Text = "Discord Phoenix : " + _first.Channel + " " + _first.Version +
                                      "  —  " + _first.Exe;
                _statusPhoenix.ForeColor = Good;
            }

            if (Installer.IsInstalled)
            {
                _statusInstall.Text = "NoxtiCord : installé";
                _statusInstall.ForeColor = Good;
            }
            else
            {
                _statusInstall.Text = "NoxtiCord : non installé";
                _statusInstall.ForeColor = Muted;
            }

            string last = Installer.LastLoaderLine();
            _statusLog.Text = last != null ? "Dernier chargement : " + last : "Dernier chargement : —";
            _statusLog.ForeColor = Muted;
        }

        void OnInstall(object sender, EventArgs e)
        {
            try
            {
                Installer.Install(Journal);
                MessageBox.Show(this,
                    "NoxtiCord est installé.\n\nOuvrez « NoxtiCord (Phoenix) » dans le menu Démarrer " +
                    "pour lancer Discord Phoenix avec le loader.",
                    "NoxtiCord", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, ex.Message, "Erreur d'installation",
                    MessageBoxButtons.OK, MessageBoxIcon.Error);
                Journal("erreur: " + ex.Message);
            }
            RefreshStatus();
        }

        void OnUninstall(object sender, EventArgs e)
        {
            try
            {
                Installer.Uninstall(Journal);
            }
            catch (Exception ex)
            {
                Journal("erreur: " + ex.Message);
            }
            RefreshStatus();
        }

        void OnLaunch(object sender, EventArgs e)
        {
            RunLaunch();
        }

        void RunLaunch()
        {
            if (_first == null)
            {
                MessageBox.Show(this,
                    "Aucune installation Discord Phoenix trouvee.\n\n" +
                    "Ouvrez Discord -> Reglages -> Phoenix -> Passer a Phoenix, " +
                    "puis relancez NoxtiCord.",
                    "NoxtiCord", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            try
            {
                if (!Installer.IsInstalled) Installer.Install(Journal);
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, ex.Message, "Erreur", MessageBoxButtons.OK, MessageBoxIcon.Error);
                return;
            }

            _btnLaunch.Enabled = false;
            ThreadPool.QueueUserWorkItem(delegate(object state)
            {
                try
                {
                    int code = Injector.Launch(_first, Paths.Dll, Journal);
                    BeginInvoke((MethodInvoker)delegate
                    {
                        Journal("phoenix termine (code " + code + ")");
                        RefreshStatus();
                        _btnLaunch.Enabled = true;
                    });
                }
                catch (Exception ex)
                {
                    Installer.Log("lancement: " + ex.Message);
                    BeginInvoke((MethodInvoker)delegate
                    {
                        Journal("erreur: " + ex.Message);
                        MessageBox.Show(this, ex.Message, "NoxtiCord",
                            MessageBoxButtons.OK, MessageBoxIcon.Error);
                        _btnLaunch.Enabled = true;
                    });
                }
            });
        }
    }

    // ---------------------------------------------------------- programme ----
    static class Program
    {
        [STAThread]
        static int Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            string mode = args.Length > 0 ? args[0].ToLowerInvariant() : "";
            try
            {
                switch (mode)
                {
                    case "--install":
                        Installer.Install(delegate(string m) { });
                        return 0;

                    case "--uninstall":
                        Installer.Uninstall(delegate(string m) { });
                        return 0;

                    case "--status":
                        {
                            PhoenixInstall p0 = Phoenix.First();
                            Console.WriteLine("phoenix: " + (p0 != null ? p0.ToString() : "absent"));
                            Console.WriteLine("installe: " + Installer.IsInstalled);
                            Console.WriteLine("loader: " + (Installer.LastLoaderLine() ?? "jamais charge"));
                            return 0;
                        }

                    case "--launch":
                        {
                            PhoenixInstall p = Phoenix.First();
                            if (p == null) { Console.Error.WriteLine("Phoenix absent"); return 2; }
                            if (!Installer.IsInstalled) Installer.Install(delegate(string m) { });
                            return Injector.Launch(p, Paths.Dll, delegate(string m) { Installer.Log(m); });
                        }

                    default:
                        Application.Run(new LauncherForm());
                        return 0;
                }
            }
            catch (Exception ex)
            {
                Installer.Log("erreur: " + ex.Message);
                if (mode == "--launch" || mode == "--install" || mode == "--uninstall")
                {
                    Console.Error.WriteLine(ex.Message);
                    return 1;
                }
                MessageBox.Show(ex.Message, "NoxtiCord", MessageBoxButtons.OK, MessageBoxIcon.Error);
                return 1;
            }
        }
    }
}
