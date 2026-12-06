import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentPropsWithRef,
  type Dispatch,
  type ReactNode,
  type RefObject,
  type SetStateAction,
} from "react";
import type { RecentProject } from "../NavRail";
import type { PickUpEntry } from "../../lib/homePickUp";

type SurfacePage = "home" | "main" | "workspace" | null;

/** The lists the real Home shows, so a walkthrough's Home can match it. */
export interface HomeSnapshot {
  projects: RecentProject[];
  projectsLoading: boolean;
  pickUp: PickUpEntry[];
  /** Home is the page open beneath the walkthrough, not an earlier visit. */
  open: boolean;
}

interface Surface {
  target: HTMLDivElement | null;
  setTarget: (target: HTMLDivElement | null) => void;
  page: SurfacePage;
  setPage: (page: SurfacePage) => void;
  projectNavigation: ReactNode;
  setProjectNavigation: (navigation: ReactNode) => void;
  /** How far the real page was scrolled when a walkthrough covered it. */
  pageScroll: RefObject<number>;
  setHome: Dispatch<SetStateAction<HomeSnapshot | null>>;
}
const Context = createContext<Surface | null>(null);
const HomeContext = createContext<HomeSnapshot | null>(null);
export const useExampleReviewSurface = () => useContext(Context);
export const useHomeSnapshot = () => useContext(HomeContext);

export function ExampleReviewSurfaceProvider({
  children,
}: {
  children: ReactNode;
}) {
  const [target, setTargetState] = useState<HTMLDivElement | null>(null);
  const targetRef = useRef<HTMLDivElement | null>(null);
  const [page, setPageState] = useState<SurfacePage>(null);
  const [projectNavigation, setProjectNavigation] = useState<ReactNode>(null);
  const [home, setHome] = useState<HomeSnapshot | null>(null);
  const pageScroll = useRef(0);
  const setTarget = useCallback((node: HTMLDivElement | null) => {
    targetRef.current = node;
    setTargetState(node);
  }, []);
  const setPage = useCallback((next: SurfacePage) => {
    // Read while the real page still shows: hiding it resets the scroll.
    const slot = targetRef.current;
    if (next && slot?.hidden)
      pageScroll.current = slot.parentElement?.scrollTop ?? 0;
    setPageState(next);
  }, []);
  const value = useMemo(
    () => ({
      target,
      setTarget,
      page,
      setPage,
      projectNavigation,
      setProjectNavigation,
      pageScroll,
      setHome,
    }),
    [target, setTarget, page, setPage, projectNavigation],
  );
  return (
    <Context.Provider value={value}>
      <HomeContext.Provider value={home}>{children}</HomeContext.Provider>
    </Context.Provider>
  );
}

/** Open a walkthrough's Home at the real Home's scroll position, so the swap
 * between them does not move anything. */
export function useMatchHomeScroll(screen: RefObject<HTMLElement | null>) {
  const surface = useExampleReviewSurface();
  const fromHome = !!useHomeSnapshot()?.open;
  const page = surface?.page;
  const pageScroll = surface?.pageScroll;
  const pending = useRef(true);
  useLayoutEffect(() => {
    if (!page || !pending.current) return;
    pending.current = false;
    if (page === "home" && fromHome && screen.current && pageScroll)
      screen.current.scrollTop = pageScroll.current;
  }, [page, fromHome, screen, pageScroll]);
}

/** Keep the user's real page mounted and unchanged beneath the tutorial. */
export function ExampleReviewSurface({
  children,
  ...attributes
}: ComponentPropsWithRef<"div">) {
  const surface = useExampleReviewSurface();
  const covered = !!surface?.page;
  const slot = surface?.target;
  const pageScroll = surface?.pageScroll;
  // Return the real page to where the reader left it.
  useLayoutEffect(() => {
    const scroller = slot?.parentElement;
    if (covered || !scroller || !pageScroll?.current) return;
    scroller.scrollTop = pageScroll.current;
    pageScroll.current = 0;
  }, [covered, slot, pageScroll]);
  if (!surface) return <div {...attributes}>{children}</div>;
  return (
    <div {...attributes}>
      <div
        style={{ display: covered ? "none" : "contents" }}
        inert={covered ? true : undefined}
      >
        {children}
      </div>
      <div
        ref={surface.setTarget}
        hidden={!covered}
        className="h-full min-h-0"
      />
    </div>
  );
}
