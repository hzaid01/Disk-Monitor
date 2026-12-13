import {useEffect, useState} from 'react';
import {check, type Update} from '@tauri-apps/plugin-updater';
import {AppShell} from '@astryxdesign/core/AppShell';
import {SideNav, SideNavHeading, SideNavItem, SideNavSection} from '@astryxdesign/core/SideNav';
import {NavIcon} from '@astryxdesign/core/NavIcon';
import {Icon} from '@astryxdesign/core/Icon';
import {Card} from '@astryxdesign/core/Card';
import {VStack} from '@astryxdesign/core/Stack';
import {Text} from '@astryxdesign/core/Text';
import {Button} from '@astryxdesign/core/Button';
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
  const [update, setUpdate] = useState<Update | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);

  // Looks for a newer release on GitHub once per start; offline or no release = no banner.
  useEffect(() => {
    check().then(setUpdate, () => {});
  }, []);

  const install = async (u: Update) => {
    let total = 0;
    let done = 0;
    setInstalling('Downloading…');
    try {
      // Windows: the installer closes WinWatch, updates it (one UAC prompt) and starts it again.
      await u.downloadAndInstall(e => {
        if (e.event === 'Started') total = e.data.contentLength ?? 0;
        if (e.event === 'Progress') {
          done += e.data.chunkLength;
          if (total) setInstalling(`Downloading… ${Math.round((done / total) * 100)}%`);
        }
        if (e.event === 'Finished') setInstalling('Installing…');
      });
    } catch (e) {
      setInstalling(`Update failed: ${String(e)}`);
    }
  };

  return (
    <AppShell
      contentPadding={0}
      sideNav={
        <SideNav
          collapsible
          resizable={{defaultWidth: 240, minWidth: 200, maxWidth: 320}}
          footer={
            update && (
              <Card padding={3}>
                <VStack gap={2}>
                  <Text weight="semibold">Update available: v{update.version}</Text>
                  {installing && <Text type="supporting" color="secondary">{installing}</Text>}
                  <Button
                    size="sm"
                    variant="primary"
                    label="Install update"
                    isDisabled={installing !== null && !installing.startsWith('Update failed')}
                    onClick={() => install(update)}
                  />
                </VStack>
              </Card>
            )
          }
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
