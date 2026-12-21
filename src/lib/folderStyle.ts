import {
  Bell,
  BookOpen,
  Bookmark,
  Briefcase,
  Camera,
  Code,
  Compass,
  Coffee,
  Flag,
  Folder,
  Gift,
  Heart,
  Home,
  Layers,
  Music,
  Plane,
  Shield,
  ShoppingBag,
  Star,
  Sun,
  Zap,
} from "@lucide/svelte";

export const FOLDER_COLORS = [
  "#0f766e",
  "#f59e0b",
  "#f97316",
  "#ef4444",
  "#ec4899",
  "#a855f7",
  "#3b82f6",
  "#06b6d4",
  "#10b981",
  "#65a30d",
  "#92400e",
  "#64748b",
] as const;

export const FOLDER_ICON_KEYS = [
  "folder",
  "book",
  "home",
  "briefcase",
  "star",
  "bell",
  "bag",
  "plane",
  "bolt",
  "coffee",
  "heart",
  "flag",
  "code",
  "camera",
  "music",
  "sun",
  "gift",
  "compass",
  "shield",
  "bookmark",
  "layers",
] as const;

export type FolderIconKey = (typeof FOLDER_ICON_KEYS)[number];

const FOLDER_ICONS: Record<FolderIconKey, typeof Folder> = {
  folder: Folder,
  book: BookOpen,
  home: Home,
  briefcase: Briefcase,
  star: Star,
  bell: Bell,
  bag: ShoppingBag,
  plane: Plane,
  bolt: Zap,
  coffee: Coffee,
  heart: Heart,
  flag: Flag,
  code: Code,
  camera: Camera,
  music: Music,
  sun: Sun,
  gift: Gift,
  compass: Compass,
  shield: Shield,
  bookmark: Bookmark,
  layers: Layers,
};

export function getFolderIcon(key?: string | null) {
  if (!key) return Folder;
  const normalized = key.trim() as FolderIconKey;
  return FOLDER_ICONS[normalized] ?? Folder;
}

export function getFolderColor(color?: string | null): string {
  const trimmed = color?.trim();
  return trimmed ? trimmed : "var(--accent-strong)";
}
