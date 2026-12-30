import { useCallback, useRef, useState } from "react";
import { useDownloads } from "./hooks/useDownloads";
import { useShortcuts } from "./hooks/useShortcuts";
import { useSpeedHistory } from "./hooks/useSpeedHistory";
import { Sidebar, type Tab } from "./components/Sidebar";
import { Toolbar } from "./components/Toolbar";
import { DownloadList } from "./components/DownloadList";
import { DownloadDetails } from "./components/DownloadDetails";
import { AddDownloadModal } from "./components/AddDownloadModal";
import { ConfirmDownloadModal } from "./components/ConfirmDownloadModal";
import * as api from "./api";
import { AIOrganizer } from "./components/AIOrganizer";
import { BrowserIntegration } from "./components/BrowserIntegration";
import { SettingsPanel } from "./components/SettingsPanel";

// The AI Organizer needs a user-supplied Gemini key plus an engine-side call; neither exists
// yet (roadmap 0.2 / 6.9). Keep the tab hidden until they do, rather than ship a dead feature.
const AI_ORGANIZER_ENABLED = false;

export default function App() {
  const dl = useDownloads();
  const { state } = dl;

  const [activeTab, setActiveTab] = useState<Tab>("dashboard");
  const [selectedCategory, setSelectedCategory] = useState<string>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [showAddModal, setShowAddModal] = useState(false);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const activeDownloads = state.downloads.filter((d) => d.status === "downloading");
  const globalSpeedBytes = activeDownloads.reduce((acc, curr) => acc + curr.speed, 0);
  const globalSpeedMB = (globalSpeedBytes / 1024 / 1024).toFixed(1);
  const speedHistory = useSpeedHistory(globalSpeedBytes);

  const { setErrorMsg } = dl;
  const openAddModal = useCallback(() => {
    setErrorMsg(null);
    setShowAddModal(true);
  }, [setErrorMsg]);
  const closeAddModal = useCallback(() => setShowAddModal(false), []);
  const focusSearch = useCallback(() => searchInputRef.current?.focus(), []);

  useShortcuts({
    onSearch: focusSearch,
    onNewDownload: openAddModal,
    newDownloadEnabled: !showAddModal,
  });

  // Browser-intercepted downloads wait for the user's answer. Ids already answered stay in a
  // set so the dialog cannot reappear while the next progress event is still in flight.
  const [answered, setAnswered] = useState<ReadonlySet<string>>(new Set());
  const pendingConfirm = showAddModal
    ? undefined
    : state.downloads.find((d) => d.awaitingConfirm && !answered.has(d.id));
  const answerConfirm = (id: string, action: (id: string) => Promise<void>) => {
    setAnswered((prev) => new Set(prev).add(id));
    action(id)
      .catch((err) => {
        // let the dialog come back so the user can retry
        setAnswered((prev) => {
          const next = new Set(prev);
          next.delete(id);
          return next;
        });
        dl.reportError(err);
      })
      .finally(() => dl.refresh());
  };

  const query = searchQuery.toLowerCase();
  const filteredDownloads = state.downloads.filter((item) => {
    const matchesCategory = selectedCategory === "all" || item.category === selectedCategory;
    const matchesSearch =
      item.name.toLowerCase().includes(query) || item.url.toLowerCase().includes(query);
    return matchesCategory && matchesSearch;
  });
  const selectedDownload = state.downloads.find((d) => d.id === dl.selectedId);

  return (
    <div className="flex h-screen bg-[#08080a] text-zinc-300 font-sans antialiased overflow-hidden select-none">
      {dl.errorMsg && (
        <div
          role="alert"
          className="fixed top-4 left-1/2 -translate-x-1/2 z-50 max-w-xl flex items-start gap-3 bg-red-950/90 border border-red-500/40 text-red-200 text-xs rounded-lg px-4 py-3 shadow-xl select-text"
        >
          <span className="flex-1 leading-relaxed">{dl.errorMsg}</span>
          <button
            aria-label="Dismiss error"
            onClick={() => dl.setErrorMsg(null)}
            className="text-red-300 hover:text-white cursor-pointer"
          >
            ✕
          </button>
        </div>
      )}

      <Sidebar
        activeTab={activeTab}
        onTabChange={setActiveTab}
        selectedCategory={selectedCategory}
        onCategoryChange={setSelectedCategory}
        downloadCount={state.downloads.length}
        globalSpeedMB={globalSpeedMB}
        saveDirectory={state.settings.saveDirectory}
        aiEnabled={AI_ORGANIZER_ENABLED}
        onAddDownload={openAddModal}
      />

      <main className="flex-1 flex flex-col min-w-0 bg-[#08080a] relative overflow-hidden">
        {activeTab === "dashboard" && (
          <div className="flex-1 flex flex-col overflow-hidden">
            <Toolbar
              searchQuery={searchQuery}
              onSearchChange={setSearchQuery}
              searchRef={searchInputRef}
              speedHistory={speedHistory}
            />
            <div className="flex-1 flex overflow-hidden">
              <DownloadList
                items={filteredDownloads}
                selectedId={dl.selectedId}
                selectedCategory={selectedCategory}
                onSelect={dl.select}
                onPause={dl.pause}
                onResume={dl.resume}
                onDelete={dl.remove}
                onOpen={dl.open}
                onReveal={dl.reveal}
                onRetry={dl.retry}
                onClearCompleted={dl.clearCompleted}
              />
              <DownloadDetails
                item={selectedDownload}
                logs={state.logs}
                onOpen={dl.open}
                onReveal={dl.reveal}
                onRetry={dl.retry}
              />
            </div>
          </div>
        )}

        {activeTab === "ai" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <AIOrganizer />
          </div>
        )}

        {activeTab === "browser" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <BrowserIntegration />
          </div>
        )}

        {activeTab === "settings" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <SettingsPanel
              settings={state.settings}
              onSaveSettings={dl.saveSettings}
              onClearCompleted={dl.clearCompleted}
              onError={dl.reportError}
            />
          </div>
        )}
      </main>

      {showAddModal && (
        <AddDownloadModal
          defaultConnections={state.settings.maxConnections}
          onClose={closeAddModal}
          onCreated={(id) => {
            dl.select(id);
            setShowAddModal(false);
            dl.refresh();
          }}
          onError={dl.reportError}
        />
      )}

      {pendingConfirm && (
        <ConfirmDownloadModal
          key={pendingConfirm.id}
          item={pendingConfirm}
          saveFolder={state.settings.saveDirectory}
          onStart={() => answerConfirm(pendingConfirm.id, api.confirmDownload)}
          onCancel={() => answerConfirm(pendingConfirm.id, api.discardDownload)}
        />
      )}
    </div>
  );
}
