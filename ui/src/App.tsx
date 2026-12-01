import {useState} from 'react';
import {AppShell} from '@astryxdesign/core/AppShell';
import {SideNav, SideNavHeading, SideNavItem, SideNavSection} from '@astryxdesign/core/SideNav';
import {NavIcon} from '@astryxdesign/core/NavIcon';
import {Icon} from '@astryxdesign/core/Icon';
import {
  ArrowDownTrayIcon,
  ChartBarIcon,
  CircleStackIcon,
  DocumentMagnifyingGlassIcon,
} from '@heroicons/react/24/outline';
import {NowPage} from './pages/Now';
import {TimelinePage} from './pages/Timeline';
import {BigFilesPage} from './pages/BigFiles';

const PAGES = {
  now: {label: 'Now', icon: ArrowDownTrayIcon, Page: NowPage},
  timeline: {label: 'Timeline', icon: ChartBarIcon, Page: TimelinePage},
  bigfiles: {label: 'Big files', icon: DocumentMagnifyingGlassIcon, Page: BigFilesPage},
} as const;
type PageKey = keyof typeof PAGES;

export default function App() {
  const [page, setPage] = useState<PageKey>('now');
  const {Page} = PAGES[page];

  return (
    <AppShell
      contentPadding={0}
      sideNav={
        <SideNav
          collapsible
          resizable={{defaultWidth: 240, minWidth: 200, maxWidth: 320}}
          header={<SideNavHeading heading="WinWatch" icon={<NavIcon icon={<Icon icon={CircleStackIcon} size="sm" />} />} />}>
          <SideNavSection title="Screens" isHeaderHidden>
            {(Object.keys(PAGES) as PageKey[]).map(key => (
              <SideNavItem
                key={key}
                label={PAGES[key].label}
                icon={PAGES[key].icon}
                isSelected={page === key}
                onClick={() => setPage(key)}
              />
            ))}
          </SideNavSection>
        </SideNav>
      }>
      <Page />
    </AppShell>
  );
}
