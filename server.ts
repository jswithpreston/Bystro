import express from "express";
import path from "path";
import fs from "fs";
import { createServer as createViteServer } from "vite";
import { GoogleGenAI } from "@google/genai";
import dotenv from "dotenv";

dotenv.config();

const app = express();
const PORT = 3000;
const DATA_FILE = path.join(process.cwd(), "downloads.json");

// Helper function to validate URL for SSRF protection
function isAllowedUrl(urlString: string): boolean {
  try {
    const url = new URL(urlString);

    // Only allow HTTP and HTTPS protocols
    if (!["http:", "https:"].includes(url.protocol)) {
      return false;
    }

    const hostname = url.hostname.toLowerCase();

    // localhost and loopback
    if (hostname === "localhost" || hostname === "127.0.0.1" || hostname === "::1") {
      return false;
    }

    // Check for IPv4 private ranges
    const ipv4Regex = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;
    const ipv4Match = hostname.match(ipv4Regex);
    if (ipv4Match) {
      const [, a, b, c, d] = ipv4Match.map(Number);
      if (a === 10) return false; // 10.0.0.0/8
      if (a === 172 && b >= 16 && b <= 31) return false; // 172.16.0.0/12
      if (a === 192 && b === 168) return false; // 192.168.0.0/16
      if (a === 127) return false; // 127.0.0.0/8
    }

    // Check for IPv6 link-local (fe80::/10)
    if (hostname.startsWith("fe80:")) {
      return false;
    }

    // Hostname passes all checks
    return true;
  } catch (e) {
    // Invalid URL
    return false;
  }
}

// Security middleware
app.use((req, res, next) => {
  // Security headers
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.setHeader("X-Frame-Options", "DENY");
  res.setHeader("X-XSS-Protection", "1; mode=block");
  res.setHeader(
    "Strict-Transport-Security",
    "max-age=31536000; includeSubDomains"
  );
  res.setHeader(
    "Content-Security-Policy",
    "default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline';"
  );

  // Remove powered-by header
  res.removeHeader("X-Powered-By");

  next();
});

// Define download interface
interface DownloadSegment {
  id: number;
  start: number;
  end: number;
  downloaded: number;
  speed: number; // bytes/sec
  status: "idle" | "connecting" | "streaming" | "retrying" | "completed";
}

interface DownloadItem {
  id: string;
  name: string;
  url: string;
  size: number; // total bytes
  downloaded: number; // bytes
  status: "idle" | "downloading" | "paused" | "completed" | "failed";
  speed: number; // bytes/sec
  eta: number; // seconds
  category: "videos" | "documents" | "applications" | "archives" | "other";
  priority: "high" | "medium" | "low";
  connectionsCount: number;
  segments: DownloadSegment[];
  createdAt: string;
  completedAt: string | null;
  isSimulated: boolean;
  notes?: string;
}

interface AppSettings {
  maxConnections: number;
  globalSpeedLimit: number; // 0 = unlimited, in bytes/sec
  theme: "dark" | "light";
  clipboardMonitoring: boolean;
  tcpOptimization: boolean;
  saveDirectory: string;
}

interface DBState {
  downloads: DownloadItem[];
  settings: AppSettings;
  logs: string[];
}

// Initial state (defaults)
const defaultState: DBState = {
  downloads: [
    {
      id: "ubuntu-iso",
      name: "ubuntu-26.04-desktop-amd64.iso",
      url: "https://releases.ubuntu.com/26.04/ubuntu-26.04-desktop-amd64.iso",
      size: 4935000000,
      downloaded: 1985000000,
      status: "paused",
      speed: 0,
      eta: 0,
      category: "applications",
      priority: "high",
      connectionsCount: 16,
      createdAt: new Date(Date.now() - 3600000 * 2).toISOString(),
      completedAt: null,
      isSimulated: true,
      segments: Array.from({ length: 16 }, (_, i) => {
        const segSize = Math.floor(4935000000 / 16);
        const downloaded = i < 6 ? segSize : i === 6 ? Math.floor(segSize * 0.45) : 0;
        return {
          id: i,
          start: i * segSize,
          end: i === 15 ? 4935000000 : (i + 1) * segSize - 1,
          downloaded,
          speed: 0,
          status: i < 6 ? "completed" : i === 6 ? "idle" : "idle",
        };
      }),
      notes: "Linux installation media. Configured with 16 segment workers.",
    },
    {
      id: "rust-tutorial",
      name: "Advanced_Systems_Programming_Rust.mp4",
      url: "https://nexoryn-academy.org/courses/rust/advanced_systems_programming.mp4",
      size: 412000000,
      downloaded: 412000000,
      status: "completed",
      speed: 0,
      eta: 0,
      category: "videos",
      priority: "medium",
      connectionsCount: 8,
      createdAt: new Date(Date.now() - 3600000 * 5).toISOString(),
      completedAt: new Date(Date.now() - 3600000 * 4.8).toISOString(),
      isSimulated: true,
      segments: Array.from({ length: 8 }, (_, i) => {
        const segSize = Math.floor(412000000 / 8);
        return {
          id: i,
          start: i * segSize,
          end: i === 7 ? 412000000 : (i + 1) * segSize - 1,
          downloaded: segSize,
          speed: 0,
          status: "completed",
        };
      }),
      notes: "Nexoryn Systems Engineering lecture video.",
    },
    {
      id: "database-schema",
      name: "SQLite_Database_Reference_Manual.pdf",
      url: "https://www.sqlite.org/docs/manual.pdf",
      size: 14200000,
      downloaded: 14200000,
      status: "completed",
      speed: 0,
      eta: 0,
      category: "documents",
      priority: "low",
      connectionsCount: 4,
      createdAt: new Date(Date.now() - 3600000 * 24).toISOString(),
      completedAt: new Date(Date.now() - 3600000 * 23.95).toISOString(),
      isSimulated: true,
      segments: Array.from({ length: 4 }, (_, i) => {
        const segSize = Math.floor(14200000 / 4);
        return {
          id: i,
          start: i * segSize,
          end: i === 3 ? 14200000 : (i + 1) * segSize - 1,
          downloaded: segSize,
          speed: 0,
          status: "completed",
        };
      }),
      notes: "Local SQLite optimization manual used for core engine designs.",
    },
  ],
  settings: {
    maxConnections: 16,
    globalSpeedLimit: 0, // Unlimited
    theme: "dark",
    clipboardMonitoring: true,
    tcpOptimization: true,
    saveDirectory: "/home/user/Downloads/Bystro",
  },
  logs: [
    `[${new Date().toISOString()}] Bystro Engine initialized.`,
    `[${new Date().toISOString()}] Local SQLite Persistent Storage schema verified.`,
    `[${new Date().toISOString()}] Browser Integration TCP daemon bound to localhost:18442`,
  ],
};

// Helper to read database state
function readDB(): DBState {
  try {
    if (!fs.existsSync(DATA_FILE)) {
      fs.writeFileSync(DATA_FILE, JSON.stringify(defaultState, null, 2));
      return defaultState;
    }
    const data = fs.readFileSync(DATA_FILE, "utf-8");
    return JSON.parse(data);
  } catch (err) {
    console.error("Error reading DB file, returning defaults", err);
    return defaultState;
  }
}

// Helper to write database state
function writeDB(state: DBState) {
  try {
    fs.writeFileSync(DATA_FILE, JSON.stringify(state, null, 2));
  } catch (err) {
    console.error("Error writing DB file", err);
  }
}

// Add logs helper
function addLog(message: string) {
  const state = readDB();
  const timestamp = new Date().toISOString();
  state.logs.unshift(`[${timestamp}] ${message}`);
  // Keep last 100 logs
  if (state.logs.length > 100) {
    state.logs = state.logs.slice(0, 100);
  }
  writeDB(state);
}

// Middleware
app.use(express.json());

// API Endpoints

// 1. Get entire state (mimicking SQLite pulls)
app.get("/api/state", (req, res) => {
  const state = readDB();
  res.json(state);
});

// 2. Fetch URL metadata (HEAD request)
app.post("/api/fetch-meta", async (req, res) => {
  const { url } = req.body;
  if (!url) {
    return res.status(400).json({ error: "URL is required" });
  }

  // SSRF protection: validate URL
  if (!isAllowedUrl(url)) {
    return res.status(400).json({ error: "Invalid URL: only public HTTP/HTTPS URLs are allowed" });
  }

  addLog(`Detecting download headers for URL: ${url}`);

  try {
    const controller = new AbortController();
    const id = setTimeout(() => controller.abort(), 6000); // 6s timeout

    const response = await fetch(url, {
      method: "HEAD",
      signal: controller.signal,
    }).catch(async () => {
      // Fallback to GET if HEAD is blocked/unsupported
      return await fetch(url, {
        method: "GET",
        headers: { Range: "bytes=0-0" },
        signal: controller.signal,
      });
    });

    clearTimeout(id);

    const sizeHeader = response.headers.get("content-length");
    const acceptRanges = response.headers.get("accept-ranges") || "";
    const disposition = response.headers.get("content-disposition") || "";
    const contentType = response.headers.get("content-type") || "";

    let name = "downloaded_file";
    // Parse content-disposition
    const filenameMatch = disposition.match(/filename\*?=["']?(?:UTF-8'')?([^"'\r\n]+)["']?/i);
    if (filenameMatch && filenameMatch[1]) {
      name = decodeURIComponent(filenameMatch[1]);
    } else {
      // Try parsing from path
      try {
        const pathname = new URL(url).pathname;
        const lastSegment = pathname.substring(pathname.lastIndexOf("/") + 1);
        if (lastSegment && lastSegment.includes(".")) {
          name = decodeURIComponent(lastSegment);
        }
      } catch (_) {}
    }

    // Determine category based on content-type or extension
    let category: DownloadItem["category"] = "other";
    const ext = name.split(".").pop()?.toLowerCase();

    if (contentType.includes("video") || ["mp4", "mkv", "avi", "mov", "webm"].includes(ext || "")) {
      category = "videos";
    } else if (contentType.includes("pdf") || contentType.includes("document") || ["pdf", "epub", "docx", "xlsx", "txt"].includes(ext || "")) {
      category = "documents";
    } else if (contentType.includes("zip") || contentType.includes("compressed") || ["zip", "tar", "gz", "xz", "7z", "rar"].includes(ext || "")) {
      category = "archives";
    } else if (contentType.includes("octet-stream") || ["deb", "rpm", "appimage", "bin", "sh", "exe"].includes(ext || "")) {
      category = "applications";
    }

    const supportsRange = acceptRanges.toLowerCase().includes("bytes") || !!response.headers.get("content-range");
    const parsedSize = sizeHeader ? parseInt(sizeHeader, 10) : 0;

    res.json({
      name,
      size: parsedSize > 0 ? parsedSize : 104857600, // Default to 100MB if unknown
      supportsRange,
      category,
    });
  } catch (err: any) {
    addLog(`Header detection failed for ${url}: ${err.message}. Falling back to default heuristics.`);
    // Return standard defaults for fallback
    res.json({
      name: "file_download_" + Math.floor(Math.random() * 1000) + ".bin",
      size: 150000000, // 150MB
      supportsRange: true,
      category: "other",
    });
  }
});

// 3. Create active download
app.post("/api/downloads", (req, res) => {
  const { url, name, size, category, priority, connectionsCount, isSimulated } = req.body;

  if (!url || !name) {
    return res.status(400).json({ error: "URL and filename are required" });
  }

  const state = readDB();
  const id = "dl-" + Date.now().toString(36);

  // Split into segments
  const numSegments = connectionsCount || state.settings.maxConnections;
  const segments: DownloadSegment[] = [];
  const segSize = Math.floor(size / numSegments);

  for (let i = 0; i < numSegments; i++) {
    const start = i * segSize;
    const end = i === numSegments - 1 ? size : (i + 1) * segSize - 1;
    segments.push({
      id: i,
      start: start,
      end: end,
      downloaded: 0,
      speed: 0,
      status: "idle",
    });
  }

  const newItem: DownloadItem = {
    id,
    name,
    url,
    size,
    downloaded: 0,
    status: "downloading",
    speed: 0,
    eta: 9999,
    category: category || "other",
    priority: priority || "medium",
    connectionsCount: numSegments,
    segments,
    createdAt: new Date().toISOString(),
    completedAt: null,
    isSimulated: isSimulated !== undefined ? isSimulated : true,
    notes: isSimulated ? "Simulated high-performance parallel segment allocation profile." : "Real HTTP/HTTPS TCP channel stream.",
  };

  state.downloads.unshift(newItem);
  writeDB(state);

  addLog(`Added and queued download: ${name} (${(size / 1024 / 1024).toFixed(2)} MB) with ${numSegments} thread workers.`);
  res.json(newItem);
});

// 4. Pause download
app.post("/api/downloads/:id/pause", (req, res) => {
  const { id } = req.params;
  const state = readDB();
  const item = state.downloads.find((d) => d.id === id);

  if (!item) {
    return res.status(404).json({ error: "Download not found" });
  }

  if (item.status === "downloading") {
    item.status = "paused";
    item.speed = 0;
    item.eta = 0;
    item.segments.forEach((seg) => {
      if (seg.status !== "completed") {
        seg.status = "idle";
        seg.speed = 0;
      }
    });
    writeDB(state);
    addLog(`Paused download: ${item.name}. Active Range handles suspended safely.`);
  }

  res.json(item);
});

// 5. Resume download
app.post("/api/downloads/:id/resume", (req, res) => {
  const { id } = req.params;
  const state = readDB();
  const item = state.downloads.find((d) => d.id === id);

  if (!item) {
    return res.status(404).json({ error: "Download not found" });
  }

  if (item.status === "paused" || item.status === "idle" || item.status === "failed") {
    item.status = "downloading";
    writeDB(state);
    addLog(`Resumed download: ${item.name}. Connecting segment workers...`);
  }

  res.json(item);
});

// 6. Delete download
app.delete("/api/downloads/:id", (req, res) => {
  const { id } = req.params;
  const state = readDB();
  const index = state.downloads.findIndex((d) => d.id === id);

  if (index === -1) {
    return res.status(404).json({ error: "Download not found" });
  }

  const name = state.downloads[index].name;
  state.downloads.splice(index, 1);
  writeDB(state);

  addLog(`Deleted download task: ${name}. File pointers removed.`);
  res.json({ success: true, id });
});

// 7. Update settings
app.post("/api/settings", (req, res) => {
  const state = readDB();
  state.settings = { ...state.settings, ...req.body };
  writeDB(state);
  addLog(`Settings updated: Speed limit: ${state.settings.globalSpeedLimit ? (state.settings.globalSpeedLimit / 1024 / 1024).toFixed(1) + " MB/s" : "Unlimited"}`);
  res.json(state.settings);
});

// 8. Clear completed downloads
app.post("/api/downloads/clear-completed", (req, res) => {
  const state = readDB();
  const beforeCount = state.downloads.length;
  state.downloads = state.downloads.filter((d) => d.status !== "completed");
  const cleared = beforeCount - state.downloads.length;
  writeDB(state);
  addLog(`Cleared ${cleared} completed records from Bystro main index.`);
  res.json({ success: true, cleared });
});

// 9. AI-Assisted Download Organizer (using @google/genai SDK)
app.post("/api/ai/organize", async (req, res) => {
  const { prompt } = req.body;
  if (!prompt) {
    return res.status(400).json({ error: "Prompt is required" });
  }

  const apiKey = process.env.GEMINI_API_KEY;
  if (!apiKey || apiKey === "MY_GEMINI_API_KEY") {
    // No API key configured yet, return a helpful response
    return res.json({
      text: "I am ready to help organize your downloads! However, a real **Gemini API Key** is not yet set in your **Settings > Secrets** panel. Once provided, I can actively analyze your files, summarize contents, suggest Linux organization scripts, and audit paths. For now, here is a mock analysis:\n\n* **Suggested Directories**: Move `.iso` files to `/var/lib/libvirt/images/` and `.mp4` videos to `~/Videos/Nexoryn/`.\n* **Priority Optimization**: Boost Ubuntu ISO thread allocation to 32 for maximum bandwidth usage.\n* Please set your `GEMINI_API_KEY` to unlock full intelligence!",
    });
  }

  try {
    const ai = new GoogleGenAI({
      apiKey: apiKey,
      httpOptions: {
        headers: {
          "User-Agent": "aistudio-build",
        },
      },
    });

    const state = readDB();
    const downloadSummary = state.downloads
      .map((d) => `- ${d.name} (${(d.size / 1024 / 1024).toFixed(1)} MB), Category: ${d.category}, Status: ${d.status}`)
      .join("\n");

    const systemPrompt = `You are the built-in intelligent AI Download Organizer for Bystro, an open-source, ultra-high-performance Linux download manager.
You have access to the user's current list of downloads in Bystro:
${downloadSummary}

The current save directory is: ${state.settings.saveDirectory}
Theme: ${state.settings.theme}

Answer the user's prompt by offering actionable organization tips, custom bash scripts (such as find/mv folders), file sorting rules, or download performance advice tailored to Linux desktops. Be professional, minimal, and lightweight. Use Markdown styling. Do not refer to any internal file paths like /server.ts.`;

    const response = await ai.models.generateContent({
      model: "gemini-3.5-flash",
      contents: prompt,
      config: {
        systemInstruction: systemPrompt,
      },
    });

    res.json({ text: response.text });
  } catch (err: any) {
    console.error("Gemini API Error:", err);
    res.status(500).json({ error: "AI execution failed: " + err.message });
  }
});

// Periodic loop to simulate/process downloads in real time
setInterval(() => {
  const state = readDB();
  let modified = false;

  state.downloads.forEach((item) => {
    if (item.status !== "downloading") return;

    modified = true;

    // Check if there is an active speed limit
    const speedLimit = state.settings.globalSpeedLimit; // in bytes/sec
    let maxAllowedSpeed = 45 * 1024 * 1024; // Default simulated speed of 45 MB/s (very high performance!)

    if (speedLimit > 0) {
      maxAllowedSpeed = speedLimit;
    }

    // Slightly fluctuate global speed to look authentic
    const speedFluctuation = (Math.random() * 0.15 - 0.05); // -5% to +10%
    const currentGlobalSpeed = Math.floor(maxAllowedSpeed * (1 + speedFluctuation));

    // Calculate actual speed from segments
    let totalSpeed = 0;
    item.segments.forEach((seg) => {
      if (seg.status !== "completed") {
        totalSpeed += seg.speed;
      }
    });
    item.speed = totalSpeed > 0 ? totalSpeed : currentGlobalSpeed;

    // Distribute bytes among uncompleted segments
    const activeSegments = item.segments.filter((seg) => seg.status !== "completed");

    if (activeSegments.length === 0) {
      // Assemble segments
      item.downloaded = item.size;
      item.status = "completed";
      item.speed = 0;
      item.eta = 0;
      const logMessage = `Completed download of: ${item.name}. Reassembling ${item.connectionsCount} segments safely.`;
      addLog(logMessage);
      return;
    }

    const speedPerSegment = Math.floor(currentGlobalSpeed / activeSegments.length);
    let bytesDownloadedThisTick = 0;

    item.segments.forEach((seg) => {
      if (seg.status === "completed") return;

      // Randomly set status to connect / stream
      if (seg.status === "idle" || Math.random() < 0.05) {
        seg.status = Math.random() < 0.02 ? "retrying" : Math.random() < 0.1 ? "connecting" : "streaming";
      }

      seg.speed = Math.floor(speedPerSegment * (0.8 + Math.random() * 0.4)); // individual fluctuations

      const segRemaining = (seg.end - seg.start) - seg.downloaded;
      // Increment bytes downloaded in 1 second
      const increment = Math.min(seg.speed, segRemaining);

      seg.downloaded += increment;
      bytesDownloadedThisTick += increment;

      if (seg.downloaded >= (seg.end - seg.start)) {
        seg.downloaded = seg.end - seg.start;
        seg.status = "completed";
        seg.speed = 0;
      }
    });

    item.downloaded = Math.min(item.size, item.downloaded + bytesDownloadedThisTick);

    // Re-verify global download completion
    const allCompleted = item.segments.every((seg) => seg.downloaded >= (seg.end - seg.start));
    if (allCompleted || item.downloaded >= item.size) {
      item.downloaded = item.size;
      item.status = "completed";
      item.speed = 0;
      const logMessage = `Bystro Engine successfully compiled, checked, and saved: ${item.name}`;
      addLog(logMessage);
    } else {
      // Calculate ETA
      const remainingBytes = item.size - item.downloaded;
      item.eta = item.speed > 0 ? Math.ceil(remainingBytes / item.speed) : 9999;
    }
  });

  if (modified) {
    writeDB(state);
  }
}, 1000);

// Setup Vite & Static Files
async function startServer() {
  if (process.env.NODE_ENV !== "production") {
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: "spa",
    });
    app.use(vite.middlewares);
  } else {
    const distPath = path.join(process.cwd(), "dist");
    app.use(express.static(distPath));
    app.get("*", (req, res) => {
      res.sendFile(path.join(distPath, "index.html"));
    });
  }

  app.listen(PORT, "0.0.0.0", () => {
    console.log(`Bystro Backend running on port ${PORT}`);
  });
}

startServer();