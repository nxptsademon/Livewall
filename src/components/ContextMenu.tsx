import { AnimatePresence, motion } from "framer-motion";
import { Check, ChevronRight } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { useUiStore, type MenuItem } from "@/store/ui";
import { cn } from "@/utils/format";

const MENU_WIDTH = 236;

function MenuList({ items, onDone }: { items: MenuItem[]; onDone: () => void }) {
  const [openIndex, setOpenIndex] = useState<number | null>(null);
  const [flip, setFlip] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const rect = ref.current?.getBoundingClientRect();
    if (rect) setFlip(rect.right + MENU_WIDTH > window.innerWidth);
  }, []);

  return (
    <div ref={ref} role="menu" className="flex flex-col py-1">
      {items.map((item, index) =>
        item.separator ? (
          <div key={`sep-${index}`} className="mx-3 my-1 h-px bg-line" />
        ) : (
          <div
            key={`${item.label}-${index}`}
            className="relative px-1"
            onMouseEnter={() => setOpenIndex(item.submenu ? index : null)}
          >
            <button
              type="button"
              role="menuitem"
              disabled={item.disabled}
              onClick={() => {
                if (item.submenu) {
                  setOpenIndex(index);
                  return;
                }
                onDone();
                item.onSelect?.();
              }}
              className={cn(
                "flex h-8 w-full items-center gap-3 rounded-md px-2.5 text-left text-[13px] transition-colors",
                "disabled:pointer-events-none disabled:opacity-40",
                item.danger ? "text-red-500 hover:bg-red-500/10" : "text-fg hover:bg-hover",
                openIndex === index && item.submenu && "bg-hover",
              )}
            >
              <span className="flex size-4 shrink-0 items-center justify-center text-muted">
                {item.checked ? <Check size={14} className="text-accent" /> : item.icon}
              </span>
              <span className="min-w-0 flex-1 truncate">{item.label}</span>
              {item.shortcut && <span className="text-[11px] text-subtle">{item.shortcut}</span>}
              {item.submenu && <ChevronRight size={14} className="text-subtle" />}
            </button>
            {item.submenu && openIndex === index && (
              <div
                className={cn(
                  "absolute top-0 z-10 rounded-lg border border-line bg-elevated shadow-float backdrop-blur-2xl",
                  flip ? "right-full mr-1" : "left-full ml-1",
                )}
                style={{ width: MENU_WIDTH }}
              >
                <div className="max-h-[60vh] overflow-y-auto">
                  <MenuList items={item.submenu} onDone={onDone} />
                </div>
              </div>
            )}
          </div>
        ),
      )}
    </div>
  );
}

export function ContextMenu() {
  const menu = useUiStore((s) => s.menu);
  const close = useUiStore((s) => s.closeMenu);
  const ref = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ x: 0, y: 0 });

  useLayoutEffect(() => {
    if (!menu || !ref.current) return;
    const { offsetWidth, offsetHeight } = ref.current;
    setPosition({
      x: Math.min(menu.x, window.innerWidth - offsetWidth - 8),
      y: Math.min(menu.y, window.innerHeight - offsetHeight - 8),
    });
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const onPointer = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) close();
    };
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && close();
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, [menu, close]);

  return (
    <AnimatePresence>
      {menu && (
        <motion.div
          ref={ref}
          key={`${menu.x}-${menu.y}`}
          initial={{ opacity: 0, scale: 0.97, y: -4 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          exit={{ opacity: 0, transition: { duration: 0.08 } }}
          transition={{ duration: 0.14, ease: [0.2, 0.8, 0.2, 1] }}
          className="fixed z-[70] rounded-lg border border-line bg-elevated shadow-float backdrop-blur-2xl"
          style={{ left: position.x, top: position.y, width: MENU_WIDTH, transformOrigin: "top left" }}
          onContextMenu={(event) => event.preventDefault()}
        >
          <MenuList items={menu.items} onDone={close} />
        </motion.div>
      )}
    </AnimatePresence>
  );
}
