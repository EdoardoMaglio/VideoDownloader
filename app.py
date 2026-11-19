# -*- coding: utf-8 -*-
"""Video Downloader - app desktop locale.

Gestisce i download usando yt-dlp (YouTube, TikTok, Instagram, X/Twitter,
Facebook, Reddit, Twitch e oltre mille siti) e gallery-dl (Pinterest).
Tutto gira sul tuo PC: nessun sito di download online.
"""
import os
import queue
import subprocess
import sys
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, scrolledtext

APP_DIR = os.path.dirname(os.path.abspath(__file__))
DEFAULT_DIR = os.path.join(os.path.expanduser("~"), "Videos")
COOKIES_FILE = os.path.join(APP_DIR, "cookies.txt")

PINTEREST_DOMAINS = ("pinterest.", "pin.it")


def is_pinterest(url: str) -> bool:
    u = url.lower().replace("https://", "").replace("http://", "")
    return u.startswith(PINTEREST_DOMAINS) or any("." + d in u for d in PINTEREST_DOMAINS)


class DownloaderApp:
    def __init__(self, root: tk.Tk) -> None:
        self.root = root
        self.root.title("Video Downloader")
        self.root.geometry("780x560")
        self.queue: "queue.Queue[str]" = queue.Queue()
        self.downloading = False

        top = tk.Frame(root)
        top.pack(fill="x", padx=10, pady=(10, 4))

        tk.Label(top, text="Cartella di destinazione:").pack(anchor="w")
        row = tk.Frame(top)
        row.pack(fill="x")
        self.dir_var = tk.StringVar(value=DEFAULT_DIR)
        tk.Entry(row, textvariable=self.dir_var).pack(side="left", fill="x", expand=True)
        tk.Button(row, text="Sfoglia...", command=self.pick_dir).pack(side="left", padx=(6, 0))

        tk.Label(top, text="Incolla i link (uno per riga):").pack(anchor="w", pady=(10, 2))
        self.links = scrolledtext.ScrolledText(root, height=8)
        self.links.pack(fill="both", expand=True, padx=10, pady=(0, 6))

        actions = tk.Frame(root)
        actions.pack(fill="x", padx=10)
        self.start_btn = tk.Button(actions, text="Scarica", width=18,
                                   command=self.start_download)
        self.start_btn.pack(side="left")
        self.status_var = tk.StringVar(value="Pronto.")
        tk.Label(actions, textvariable=self.status_var, anchor="e").pack(side="right", fill="x", expand=True)

        tk.Label(root, text="Log:").pack(anchor="w", padx=10, pady=(6, 0))
        self.log = scrolledtext.ScrolledText(root, height=10, state="disabled")
        self.log.pack(fill="both", expand=True, padx=10, pady=(0, 10))

        root.after(100, self.poll_queue)

    def pick_dir(self) -> None:
        d = filedialog.askdirectory(initialdir=self.dir_var.get() or DEFAULT_DIR)
        if d:
            self.dir_var.set(d)

    def write_log(self, text: str) -> None:
        self.log.configure(state="normal")
        self.log.insert("end", text)
        self.log.see("end")
        self.log.configure(state="disabled")

    def poll_queue(self) -> None:
        try:
            while True:
                line = self.queue.get_nowait()
                self.write_log(line)
        except queue.Empty:
            pass
        self.root.after(100, self.poll_queue)

    def start_download(self) -> None:
        if self.downloading:
            return
        urls = [u.strip() for u in self.links.get("1.0", "end").splitlines() if u.strip()]
        if not urls:
            messagebox.showwarning("Video Downloader", "Inserisci almeno un link.")
            return
        outdir = self.dir_var.get().strip() or DEFAULT_DIR
        os.makedirs(outdir, exist_ok=True)
        self.downloading = True
        self.start_btn.configure(state="disabled")
        self.status_var.set("Download in corso...")
        threading.Thread(target=self.download_all, args=(urls, outdir), daemon=True).start()

    def build_command(self, url: str, outdir: str) -> list[str]:
        python = sys.executable
        if is_pinterest(url):
            cmd = [python, "-m", "gallery_dl", "--directory", outdir, url]
        else:
            cmd = [python, "-m", "yt_dlp", "--newline",
                   "-f", "bv*+ba/b", "--merge-output-format", "mp4",
                   "--paths", outdir, "--no-playlist"]
            if os.path.isfile(COOKIES_FILE):
                cmd += ["--cookies", COOKIES_FILE]
            cmd.append(url)
        return cmd

    def download_all(self, urls: list[str], outdir: str) -> None:
        ok, fail = 0, 0
        creationflags = 0x08000000 if os.name == "nt" else 0  # CREATE_NO_WINDOW
        try:
            for i, url in enumerate(urls, 1):
                engine = "gallery-dl" if is_pinterest(url) else "yt-dlp"
                self.queue.put(f"\n[{i}/{len(urls)}] {url}\n(motore: {engine})\n")
                cmd = self.build_command(url, outdir)
                try:
                    proc = subprocess.Popen(
                        cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                        text=True, encoding="utf-8", errors="replace",
                        creationflags=creationflags)
                    for line in proc.stdout:
                        self.queue.put(line)
                    proc.wait()
                    if proc.returncode == 0:
                        ok += 1
                        self.queue.put("-> COMPLETATO\n")
                    else:
                        fail += 1
                        self.queue.put(f"-> ERRORE (codice {proc.returncode})\n")
                except Exception as exc:  # noqa: BLE001
                    fail += 1
                    self.queue.put(f"-> ERRORE: {exc}\n")
        finally:
            summary = f"Fine. Completati: {ok}, errori: {fail}. Salvati in: {outdir}"
            self.queue.put("\n" + summary + "\n")
            self.downloading = False
            self.root.after(0, lambda: (self.start_btn.configure(state="normal"),
                                        self.status_var.set(summary)))


def main() -> None:
    root = tk.Tk()
    DownloaderApp(root)
    root.mainloop()


if __name__ == "__main__":
    main()
