import type { ReactNode } from "react";
import { create } from "zustand";

export type Page = "library" | "display" | "settings";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  title: string;
  body?: string;
}

export interface MenuItem {
  label?: string;
  icon?: ReactNode;
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  separator?: boolean;
  checked?: boolean;
  onSelect?: () => void;
  submenu?: MenuItem[];
}

export interface PromptField {
  label: string;
  value?: string;
  placeholder?: string;
  required?: boolean;
}

export type DialogRequest =
  | {
      type: "prompt";
      title: string;
      fields: PromptField[];
      confirm: string;
      resolve: (values: string[] | null) => void;
    }
  | {
      type: "confirm";
      title: string;
      body: string;
      confirm: string;
      danger?: boolean;
      resolve: (ok: boolean) => void;
    };

interface UiState {
  page: Page;
  /** Monitor the user is choosing a wallpaper for (from the Display page). */
  pickingFor: string | null;
  previewId: string | null;
  menu: { x: number; y: number; items: MenuItem[] } | null;
  dialog: DialogRequest | null;
  toasts: Toast[];
  setPage: (page: Page) => void;
  pickFor: (monitorId: string | null) => void;
  setPreview: (id: string | null) => void;
  openMenu: (x: number, y: number, items: MenuItem[]) => void;
  closeMenu: () => void;
  toast: (toast: Omit<Toast, "id">) => void;
  dismissToast: (id: number) => void;
  prompt: (options: { title: string; fields: PromptField[]; confirm: string }) => Promise<string[] | null>;
  confirm: (options: { title: string; body: string; confirm: string; danger?: boolean }) => Promise<boolean>;
  closeDialog: () => void;
}

let nextToastId = 1;
const TOAST_MS = 4200;

export const useUiStore = create<UiState>((set, get) => ({
  page: "library",
  pickingFor: null,
  previewId: null,
  menu: null,
  dialog: null,
  toasts: [],

  setPage: (page) => set({ page, menu: null }),
  pickFor: (monitorId) => set({ pickingFor: monitorId, page: monitorId ? "library" : get().page }),
  setPreview: (previewId) => set({ previewId, menu: null }),
  openMenu: (x, y, items) => set({ menu: { x, y, items } }),
  closeMenu: () => set({ menu: null }),

  toast: (toast) => {
    const id = nextToastId++;
    set({ toasts: [...get().toasts.slice(-3), { ...toast, id }] });
    window.setTimeout(() => get().dismissToast(id), toast.kind === "error" ? TOAST_MS * 1.6 : TOAST_MS);
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),

  prompt: (options) =>
    new Promise((resolve) => {
      get().dialog?.type === "prompt" && get().closeDialog();
      set({ dialog: { type: "prompt", ...options, resolve }, menu: null });
    }),
  confirm: (options) =>
    new Promise((resolve) => {
      set({ dialog: { type: "confirm", ...options, resolve }, menu: null });
    }),
  closeDialog: () => {
    const dialog = get().dialog;
    if (!dialog) return;
    set({ dialog: null });
    if (dialog.type === "prompt") dialog.resolve(null);
    else dialog.resolve(false);
  },
}));
