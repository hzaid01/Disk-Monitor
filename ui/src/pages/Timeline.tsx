import {useCallback, useEffect, useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {Layout, LayoutContent, LayoutHeader} from '@astryxdesign/core/Layout';
import {VStack, HStack} from '@astryxdesign/core/Stack';
import {Card} from '@astryxdesign/core/Card';
import {Text} from '@astryxdesign/core/Text';
import {Heading} from '@astryxdesign/core/Heading';
import {Table} from '@astryxdesign/core/Table';
import {pixel, type TableColumn} from '@astryxdesign/core/Table';
import {Button} from '@astryxdesign/core/Button';
import {Token} from '@astryxdesign/core/Token';
import {Banner} from '@astryxdesign/core/Banner';
import {useToast} from '@astryxdesign/core/Toast';
import {useImperativeAlertDialog} from '@astryxdesign/core/AlertDialog';
import {LineChart, Line, XAxis, YAxis, CartesianGrid, Tooltip, ResponsiveContainer, ReferenceArea} from 'recharts';
import {fmtBytes, fmtTime, isProtected} from '../format';

// Shapes of winwatch_core::Timeline (ui/src-tauri/src/lib.rs `timeline`). Times are unix seconds.
type Pair = [path: string, bytes: number];
type Drop = {from: number; to: number; bytes: number; files: Pair[]; downloads: string[]};
type Timeline = {free: [number, number][]; drops: Drop[]; scan: {from: number; to: number; folders: Pair[]} | null};
type Change = {path: string; bytes: number};
const rows = (v: Pair[]): Change[] => v.map(([path, bytes]) => ({path, bytes}));

const POLL_MS = 60_000;

// Chart styling copied from the Astryx dashboard template: theme tokens with fallbacks.
const AXIS_TICK = {fontSize: 'var(--font-size-sm, 12px)', fill: 'var(--color-text-secondary, #445564)'};
const GRID_STROKE = 'var(--color-border, rgba(5, 54, 89, 0.1))';
const BLUE = 'var(--color-data-categorical-blue, #0171E3)';
const DROP_FILL = 'var(--color-data-categorical-orange, #EB6E00)';

export function TimelinePage() {
  const showToast = useToast();
  const confirm = useImperativeAlertDialog();
  const [data, setData] = useState<Timeline | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [cache, setCache] = useState<number | null>(null);

  const refresh = useCallback(() => {
    invoke<Timeline>('timeline').then(
      t => {
        setData(t);
        setError(null);
      },
      e => setError(String(e)),
    );
  }, []);

  useEffect(() => {
    refresh();
    invoke<number>('do_cache_bytes').then(setCache, () => setCache(null));
    const id = setInterval(refresh, POLL_MS);
    return () => clearInterval(id);
  }, [refresh]);

  const deletePath = ({path, bytes}: Change) =>
    confirm.show({
      title: 'Delete permanently?',
      description: `${path} (${fmtBytes(bytes)}) will be deleted permanently. It does not go to the Recycle Bin and cannot be undone.`,
      actionLabel: 'Delete permanently',
      onAction: () => {
        confirm.hide();
        invoke('delete_path', {path}).then(() => {
          showToast({body: `Deleted ${path}.`});
          refresh();
        }, e => showToast({body: `Delete failed: ${String(e)}`, type: 'error'}));
      },
    });

  const clearCache = () =>
    confirm.show({
      title: 'Clear Delivery Optimization cache?',
      description: `Windows keeps ${fmtBytes(cache ?? 0)} of already-downloaded update files to share with other PCs. Clearing it frees that space; Windows downloads them again if it needs them.`,
      actionLabel: 'Clear cache',
      onAction: () => {
        confirm.hide();
        invoke('clear_do_cache')
          .then(() => invoke<number>('do_cache_bytes'))
          .then(left => {
            showToast({body: `Cache cleared. ${fmtBytes(left)} left (files in use stay).`});
            setCache(left);
          }, e => showToast({body: `Clearing the cache failed (needs administrator): ${String(e)}`, type: 'error'}));
      },
    });

  const columns = (header: string): TableColumn<Change>[] => [
    {key: 'path', header, renderCell: c => <Text maxLines={1} wordBreak="break-all">{c.path}</Text>},
    {key: 'bytes', header: 'Change', align: 'end', width: pixel(110), renderCell: c => <Text hasTabularNumbers>{c.bytes > 0 ? '+' : '−'}{fmtBytes(Math.abs(c.bytes))}</Text>},
    {
      key: 'action',
      header: '',
      align: 'end',
      width: pixel(130),
      renderCell: c =>
        c.bytes <= 0 ? null : isProtected(c.path) ? (
          <Button size="sm" variant="ghost" label="Protected" isDisabled tooltip="System folder: WinWatch never deletes here." />
        ) : (
          <Button size="sm" variant="destructive" label="Delete" onClick={() => deletePath(c)} />
        ),
    },
  ];

  const free = (data?.free ?? []).map(([t, f]) => ({t: t * 1000, free: f}));

  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={1}>
            <Heading level={1}>Timeline</Heading>
            <Text color="secondary">C: free space over the last 7 days, and what used it up.</Text>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent padding={6}>
          <VStack gap={6}>
            {error && <Banner status="warning" title="No history to show" description={error} collapsible={false} />}

            <Card padding={6}>
              <VStack gap={4}>
                <VStack gap={1}>
                  <Heading level={3}>C: free space</Heading>
                  <Text type="supporting" color="secondary">
                    {free.length < 2 ? 'The chart fills in while WinWatch runs.' : 'Shaded hours are drops explained below.'}
                  </Text>
                </VStack>
                <ResponsiveContainer width="100%" height={260}>
                  <LineChart data={free} margin={{top: 12, right: 16, left: 0, bottom: 4}}>
                    <CartesianGrid horizontal vertical={false} stroke={GRID_STROKE} />
                    {data?.drops.map(d => <ReferenceArea key={d.from} x1={d.from * 1000} x2={d.to * 1000} fill={DROP_FILL} fillOpacity={0.12} />)}
                    <XAxis
                      dataKey="t"
                      type="number"
                      domain={['dataMin', 'dataMax']}
                      tickFormatter={(t: number) => fmtTime(t)}
                      tick={AXIS_TICK}
                      axisLine={false}
                      tickLine={false}
                    />
                    <YAxis tick={AXIS_TICK} axisLine={false} tickLine={false} width={64} tickFormatter={fmtBytes} domain={['dataMin - 1e9', 'dataMax + 1e9']} />
                    <Tooltip formatter={v => [fmtBytes(Number(v)), 'Free']} labelFormatter={t => fmtTime(Number(t))} cursor={{stroke: GRID_STROKE}} />
                    <Line type="linear" dataKey="free" stroke={BLUE} strokeWidth={1.5} dot={false} isAnimationActive={false} />
                  </LineChart>
                </ResponsiveContainer>
              </VStack>
            </Card>

            {cache !== null && cache > 0 && (
              <Card padding={4}>
                <HStack gap={4} vAlign="center" hAlign="between">
                  <VStack gap={0.5}>
                    <Text weight="semibold">Delivery Optimization cache: {fmtBytes(cache)}</Text>
                    <Text type="supporting" color="secondary">Old Windows Update files kept to share with other PCs.</Text>
                  </VStack>
                  <Button label="Clear cache" onClick={clearCache} />
                </HStack>
              </Card>
            )}

            {data?.drops.map(d => (
              <VStack key={d.from} gap={2}>
                <HStack gap={2} vAlign="center">
                  <Heading level={3}>−{fmtBytes(d.bytes)}</Heading>
                  <Text color="secondary">{fmtTime(d.from * 1000)} → {fmtTime(d.to * 1000, false)}</Text>
                </HStack>
                {d.downloads.length > 0 && (
                  <HStack gap={2} vAlign="center">
                    <Text type="supporting" color="secondary">Downloading at the time:</Text>
                    {d.downloads.map(n => <Token key={n} size="sm" color="blue" label={n} />)}
                  </HStack>
                )}
                {d.files.length > 0 ? (
                  <Table<Change> data={rows(d.files)} columns={columns('File that grew')} idKey="path" density="compact" textOverflow="truncate" />
                ) : (
                  <Text type="supporting" color="secondary">File names need WinWatch to run as administrator. The folder scan below still shows what grew.</Text>
                )}
              </VStack>
            ))}

            <VStack gap={2}>
              <VStack gap={0.5}>
                <Heading level={3}>Since the last folder scan</Heading>
                <Text type="supporting" color="secondary">
                  {data?.scan
                    ? `Folders that changed between ${fmtTime(data.scan.from * 1000)} and ${fmtTime(data.scan.to * 1000)}.`
                    : 'WinWatch scans C: once a day. The compare shows up after the second scan.'}
                </Text>
              </VStack>
              {data?.scan && (
                <Table<Change>
                  data={rows(data.scan.folders)}
                  columns={columns('Folder')}
                  idKey="path"
                  density="compact"
                  textOverflow="truncate"
                  emptyState={<Text color="secondary">No folder changed by 10 MB or more.</Text>}
                />
              )}
            </VStack>
          </VStack>
          {confirm.element}
        </LayoutContent>
      }
    />
  );
}
