import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { cx } from "../lib/cx";
import { IconButton } from "./IconButton";
import styles from "./MenuButton.module.css";

export interface MenuItem {
  label: string;
  onSelect: () => void;
  /** Drawn in the danger color: Delete. */
  danger?: boolean;
  disabled?: boolean;
  /** Tooltip, for example why the item is disabled. */
  title?: string;
}

export interface MenuButtonProps {
  /** What the button is for, such as "Options for Standup". Read by screen readers and shown as the tooltip. */
  label: string;
  /** The icon on the button. */
  icon: ReactNode;
  items: readonly MenuItem[];
  className?: string;
}

const ITEM = '[role="menuitem"]:not(:disabled)';

/** The gap between the button and its menu, and the least room kept to the window's edge. */
const GAP = 4;

/**
 * Where the menu goes, in window coordinates: under the button with their
 * right edges lined up, or over it when there is not room enough below.
 */
function placeMenu(button: DOMRect, menuHeight: number): CSSProperties {
  const right = window.innerWidth - button.right;
  const below = window.innerHeight - button.bottom - GAP;
  const above = button.top - GAP;
  if (menuHeight + GAP > below && above > below) {
    return { right, bottom: window.innerHeight - button.top + GAP };
  }
  return { right, top: button.bottom + GAP };
}

/**
 * An icon button that opens a short menu of actions under it, right edges
 * lined up, or over it near the bottom of the window. The menu is drawn at the
 * end of the page, pinned to the window, so a card or scroll area around the
 * button never cuts it off or grows to make room for it; scrolling or resizing
 * the window closes it. The arrow keys, Home and End move between the items, Escape and
 * Tab close it, and so does a press anywhere else. Choosing an item closes the
 * menu, puts the focus back on the button, then runs the item.
 *
 * Keys handled here are marked handled, so a `List` around it does not also
 * move between its rows.
 */
export function MenuButton({ label, icon, items, className }: MenuButtonProps) {
  const [open, setOpen] = useState(false);
  const wrapper = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const menuId = useId();
  const [place, setPlace] = useState<CSSProperties | null>(null);

  function close(refocus: boolean) {
    setOpen(false);
    setPlace(null);
    if (refocus) trigger.current?.focus();
  }

  // The menu is measured where it is first drawn, hidden, then placed before
  // the window paints, and then the focus goes on its first item that can be
  // chosen.
  useLayoutEffect(() => {
    if (!open || place !== null) return;
    const button = trigger.current?.getBoundingClientRect();
    const height = menu.current?.offsetHeight ?? 0;
    if (button !== undefined) setPlace(placeMenu(button, height));
  }, [open, place]);

  useEffect(() => {
    if (open && place !== null) {
      menu.current?.querySelector<HTMLElement>(ITEM)?.focus();
    }
  }, [open, place]);

  useEffect(() => {
    if (!open) return;
    function onPointerDown(event: Event) {
      const target = event.target;
      if (
        target instanceof Node &&
        !wrapper.current?.contains(target) &&
        !menu.current?.contains(target)
      ) {
        setOpen(false);
        setPlace(null);
      }
    }
    // The menu is pinned to the window, so it would stay put while the button
    // scrolls away: close it instead.
    function onMove() {
      setOpen(false);
      setPlace(null);
    }
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("scroll", onMove, true);
    window.addEventListener("resize", onMove);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("scroll", onMove, true);
      window.removeEventListener("resize", onMove);
    };
  }, [open]);

  function moveFocus(key: string) {
    const root = menu.current;
    if (root === null) return;
    const enabled = Array.from(root.querySelectorAll<HTMLElement>(ITEM));
    if (enabled.length === 0) return;
    const index = enabled.findIndex((item) => item === document.activeElement);
    const last = enabled.length - 1;
    const next =
      key === "Home"
        ? 0
        : key === "End"
          ? last
          : key === "ArrowDown"
            ? index < 0
              ? 0
              : Math.min(index + 1, last)
            : index < 0
              ? last
              : Math.max(index - 1, 0);
    enabled[next].focus();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    switch (event.key) {
      case "Escape":
        if (open) {
          event.preventDefault();
          event.stopPropagation();
          close(true);
        }
        break;
      case "ArrowDown":
      case "ArrowUp":
        event.preventDefault();
        if (open) moveFocus(event.key);
        else setOpen(true);
        break;
      case "Home":
      case "End":
        if (open) {
          event.preventDefault();
          moveFocus(event.key);
        }
        break;
      // The focus goes back on the button first, so Tab moves on from there
      // rather than from the menu at the end of the page.
      case "Tab":
        if (open) close(true);
        break;
    }
  }

  return (
    <div
      ref={wrapper}
      className={cx(styles.menuButton, className)}
      onKeyDown={onKeyDown}
    >
      <IconButton
        ref={trigger}
        label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        className={cx(open && styles.pressed)}
        onClick={() => (open ? close(false) : setOpen(true))}
      >
        {icon}
      </IconButton>
      {open &&
        createPortal(
          <div
            ref={menu}
            id={menuId}
            role="menu"
            aria-label={label}
            className={styles.menu}
            style={place ?? { visibility: "hidden" }}
          >
            {items.map((item) => (
              <button
                key={item.label}
                type="button"
                role="menuitem"
                className={cx(styles.item, item.danger && styles.danger)}
                disabled={item.disabled}
                title={item.title}
                onClick={() => {
                  close(true);
                  item.onSelect();
                }}
              >
                {item.label}
              </button>
            ))}
          </div>,
          document.body,
        )}
    </div>
  );
}
