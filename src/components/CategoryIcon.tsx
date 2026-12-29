import { FileText, Video, Archive, Globe } from "lucide-react";

export function CategoryIcon({ category }: { category: string }) {
  switch (category) {
    case "videos":
      return <Video className="w-3.5 h-3.5" />;
    case "documents":
      return <FileText className="w-3.5 h-3.5" />;
    case "archives":
      return <Archive className="w-3.5 h-3.5" />;
    default:
      return <Globe className="w-3.5 h-3.5" />;
  }
}
