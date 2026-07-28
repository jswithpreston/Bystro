import React, { useState, useRef, useEffect } from "react";
import { Sparkles, Send, Terminal, Loader2, Bot, User, Trash2 } from "lucide-react";

interface Message {
  id: string;
  sender: "user" | "ai";
  text: string;
  timestamp: string;
}

export function AIOrganizer() {
  const [messages, setMessages] = useState<Message[]>([
    {
      id: "welcome",
      sender: "ai",
      text: "Hello! I am **Bystro AI**, your intelligent Linux download organizer. Powered by **Gemini 3.5**, I can help you organize files, extract content tags, generate bash scripts to manage your directory hierarchies, or optimize connection allocations. Ask me anything!",
      timestamp: new Date().toLocaleTimeString(),
    },
  ]);
  const [inputValue, setInputValue] = useState("");
  const [isLoading, setIsLoading] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    scrollRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, isLoading]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!inputValue.trim() || isLoading) return;

    const userText = inputValue;
    setInputValue("");

    const newMsg: Message = {
      id: "msg-" + Date.now(),
      sender: "user",
      text: userText,
      timestamp: new Date().toLocaleTimeString(),
    };

    setMessages((prev) => [...prev, newMsg]);
    setIsLoading(true);

    try {
      const response = await fetch("/api/ai/organize", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ prompt: userText }),
      });

      const data = await response.json();
      if (data.error) {
        throw new Error(data.error);
      }

      setMessages((prev) => [
        ...prev,
        {
          id: "ai-" + Date.now(),
          sender: "ai",
          text: data.text || "No response received.",
          timestamp: new Date().toLocaleTimeString(),
        },
      ]);
    } catch (err: any) {
      setMessages((prev) => [
        ...prev,
        {
          id: "err-" + Date.now(),
          sender: "ai",
          text: `⚠️ **Operation Failed**: ${err.message || "Failed to contact Gemini engine. Check your secrets settings."}`,
          timestamp: new Date().toLocaleTimeString(),
        },
      ]);
    } finally {
      setIsLoading(false);
    }
  };

  const clearChat = () => {
    setMessages([
      {
        id: "welcome",
        sender: "ai",
        text: "Chat cleared! How can I assist you with your Bystro downloads or directory scripting today?",
        timestamp: new Date().toLocaleTimeString(),
      },
    ]);
  };

  // Basic custom markdown renderer to support code blocks and bold formatting beautifully
  const renderFormattedText = (text: string) => {
    const lines = text.split("\n");
    let inCodeBlock = false;
    let codeContent: string[] = [];

    return lines.map((line, idx) => {
      // Check for code blocks
      if (line.trim().startsWith("```")) {
        if (inCodeBlock) {
          inCodeBlock = false;
          const codeText = codeContent.join("\n");
          codeContent = [];
          return (
            <div key={idx} className="my-3 bg-zinc-950 border border-zinc-850 rounded overflow-hidden">
              <div className="bg-zinc-900 px-3 py-1.5 border-b border-zinc-850 flex items-center justify-between text-[11px] text-zinc-400 font-mono">
                <span>Bash / Linux Command Script</span>
                <span className="text-emerald-400">Ctrl+C</span>
              </div>
              <pre className="p-3 overflow-x-auto text-xs text-emerald-400 font-mono select-text leading-relaxed">
                <code>{codeText}</code>
              </pre>
            </div>
          );
        } else {
          inCodeBlock = true;
          return null;
        }
      }

      if (inCodeBlock) {
        codeContent.push(line);
        return null;
      }

      // Check for inline code
      let formattedLine = line;
      // Bold text formatting
      formattedLine = formattedLine.replace(/\*\*(.*?)\*\*/g, '<strong class="text-emerald-400 font-semibold">$1</strong>');
      // Inline code
      formattedLine = formattedLine.replace(/`(.*?)`/g, '<code class="bg-zinc-900 border border-zinc-800 px-1 py-0.5 rounded font-mono text-[11px] text-zinc-300">$1</code>');
      // Lists
      if (formattedLine.trim().startsWith("* ")) {
        return (
          <li
            key={idx}
            className="text-xs text-zinc-300 ml-4 list-disc mt-1.5 pl-1 leading-relaxed"
            dangerouslySetInnerHTML={{ __html: formattedLine.trim().substring(2) }}
          />
        );
      }

      return (
        <p
          key={idx}
          className="text-xs text-zinc-300 mt-2 leading-relaxed font-sans min-h-[1rem]"
          dangerouslySetInnerHTML={{ __html: formattedLine }}
        />
      );
    });
  };

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg flex flex-col h-[540px]" id="ai-organizer-container">
      {/* Header */}
      <div className="bg-zinc-900 border-b border-zinc-800 px-5 py-4 flex items-center justify-between shrink-0 rounded-t-lg">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-full bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center">
            <Sparkles className="w-4 h-4 text-emerald-400 animate-pulse" />
          </div>
          <div>
            <h3 className="font-sans font-semibold text-sm text-zinc-100 flex items-center gap-1.5">
              Bystro Intelligent Copilot
            </h3>
            <p className="text-[10px] text-zinc-500 font-mono">Gemini 3.5 Neural Assistant</p>
          </div>
        </div>
        <button
          onClick={clearChat}
          className="p-1.5 rounded text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 transition-colors"
          title="Clear Conversation"
        >
          <Trash2 className="w-4 h-4" />
        </button>
      </div>

      {/* Messages area */}
      <div className="flex-1 p-5 overflow-y-auto space-y-4 custom-scrollbar select-text">
        {messages.map((msg) => (
          <div
            key={msg.id}
            className={`flex gap-3 max-w-[85%] ${msg.sender === "user" ? "ml-auto flex-row-reverse" : "mr-auto"}`}
          >
            <div
              className={`w-7 h-7 rounded-full flex items-center justify-center shrink-0 border ${
                msg.sender === "user"
                  ? "bg-zinc-800 border-zinc-700 text-zinc-300"
                  : "bg-emerald-500/10 border-emerald-500/20 text-emerald-400"
              }`}
            >
              {msg.sender === "user" ? <User className="w-3.5 h-3.5" /> : <Bot className="w-3.5 h-3.5" />}
            </div>

            <div
              className={`p-3.5 rounded-lg border text-xs leading-relaxed ${
                msg.sender === "user"
                  ? "bg-zinc-900 border-zinc-800 text-zinc-200 rounded-tr-none"
                  : "bg-zinc-900/40 border-zinc-900 text-zinc-300 rounded-tl-none"
              }`}
            >
              <div className="space-y-1">{renderFormattedText(msg.text)}</div>
              <span className="text-[9px] text-zinc-500 font-mono mt-2 block text-right">
                {msg.timestamp}
              </span>
            </div>
          </div>
        ))}

        {isLoading && (
          <div className="flex gap-3 max-w-[80%] mr-auto items-center">
            <div className="w-7 h-7 rounded-full bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center shrink-0">
              <Bot className="w-3.5 h-3.5 text-emerald-400" />
            </div>
            <div className="p-3.5 rounded-lg border border-zinc-900 bg-zinc-900/20 text-zinc-500 font-mono text-xs flex items-center gap-2">
              <Loader2 className="w-4 h-4 text-emerald-400 animate-spin" />
              Gemini processing ranges & indexing directories...
            </div>
          </div>
        )}
        <div ref={scrollRef} />
      </div>

      {/* Input Form */}
      <form onSubmit={handleSubmit} className="p-4 bg-zinc-900 border-t border-zinc-800 rounded-b-lg shrink-0">
        <div className="flex items-center gap-2">
          <input
            type="text"
            value={inputValue}
            onChange={(e) => setInputValue(e.target.value)}
            placeholder="Ask AI to write an organize script, recommend targets, etc. (e.g., 'Suggest bash move command')"
            className="flex-1 bg-zinc-950 border border-zinc-800 rounded px-3 py-2 text-xs font-sans text-zinc-200 placeholder-zinc-600 focus:outline-hidden focus:border-emerald-500 transition-colors"
            disabled={isLoading}
          />
          <button
            type="submit"
            className="bg-emerald-500 text-zinc-950 font-sans font-medium text-xs px-4 py-2 rounded flex items-center gap-1.5 hover:bg-emerald-400 active:scale-95 transition-all cursor-pointer disabled:opacity-50"
            disabled={isLoading || !inputValue.trim()}
          >
            <Send className="w-3.5 h-3.5" />
            Send
          </button>
        </div>
        <div className="flex items-center gap-1 mt-2 text-[10px] text-zinc-500 font-mono">
          <Terminal className="w-3 h-3 text-zinc-600" />
          <span>Press Enter to send. Use standard shell logic or clean prompts.</span>
        </div>
      </form>
    </div>
  );
}
