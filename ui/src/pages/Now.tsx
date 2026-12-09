import {useCallback, useEffect, useRef, useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {Layout, LayoutContent, LayoutHeader} from '@astryxdesign/core/Layout';
import {VStack, HStack} from '@astryxdesign/core/Stack';
import {Grid} from '@astryxdesign/core/Grid';
import {Card} from '@astryxdesign/core/Card';
import {Text} from '@astryxdesign/core/Text';
import {Heading} from '@astryxdesign/core/Heading';
import {Table, pixel, proportional, type TableColumn} from '@astryxdesign/core/Table';
import {ProgressBar} from '@astryxdesign/core/ProgressBar';
import {Button} from '@astryxdesign/core/Button';
import {Token} from '@astryxdesign/core/Token';
import {Banner} from '@astryxdesign/core/Banner';
import {StatusDot} from '@astryxdesign/core/StatusDot';
import {Selector} from '@astryxdesign/core/Selector';
import {useToast} from '@astryxdesign/core/Toast';
import {useImperativeAlertDialog} from '@astryxdesign/core/AlertDialog';
import {fmtBytes, fmtSpeed} from '../format';

// Shapes of the Rust commands in ui/src-tauri/src/lib.rs.
type Row = {
  name: string;
  source: 'do' | 'bits';
  source_id: string;
  display_name: string;
  caller: string;
  url_host: string;
  bytes_done: number;
  bytes_total: number;
  state: string;
  priority: string;
  bps: number; // computed here from the previous poll
};
type Update = {id: string; title: string; is_downloaded: boolean; is_hidden: boolean; max_download_bytes: number};
type Status = {is_admin: boolean; bandwidth: [kbs: number, pct: number] | null}; // 0 = not set

const POLL_MS = 10_000;
const SOURCE = {do: {label: 'Delivery Optimization', color: 'blue'}, bits: {label: 'BITS', color: 'purple'}} as const;

export function NowPage() {
  const showToast = useToast();
  const confirm = useImperativeAlertDialog();
  const [status, setStatus] = useState<Status | null>(null);
  const [rows, setRows] = useState<Row[] | null>(null);
  const [updates, setUpdates] = useState<Update[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const prev = useRef(new Map<string, {bytes: number; at: number}>());

  const fail = (what: string) => (e: unknown) => showToast({body: `${what} failed: ${String(e)}`, type: 'error'});

  const refreshDownloads = useCallback(async () => {
    try {
      const res = await invoke<{rows: Omit<Row, 'bps'>[]; all_users: boolean}>('list_downloads');
      const now = Date.now();
      const next = new Map<string, {bytes: number; at: number}>();
      setRows(
        res.rows.map(r => {
          const p = prev.current.get(r.source_id);
          next.set(r.source_id, {bytes: r.bytes_done, at: now});
          const bps = p && now > p.at ? Math.max(0, ((r.bytes_done - p.bytes) * 1000) / (now - p.at)) : 0;
          return {...r, bps};
        }),
      );
      prev.current = next;
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const refreshUpdates = useCallback(() => {
    setUpdates(null);
    invoke<Update[]>('list_updates').then(setUpdates, e => {
      setUpdates([]);
      fail('Checking Windows Update')(e);
    });
  }, []);

  useEffect(() => {
    invoke<Status>('status').then(setStatus, fail('Reading status'));
    refreshDownloads();
    refreshUpdates();
    const id = setInterval(refreshDownloads, POLL_MS);
    return () => clearInterval(id);
  }, [refreshDownloads, refreshUpdates]);

  const ask = (title: string, description: string, actionLabel: string, run: () => Promise<unknown>, done: string) =>
    confirm.show({
      title,
      description,
      actionLabel,
      onAction: () => {
        confirm.hide();
        run().then(() => {
          showToast({body: done});
          refreshDownloads();
        }, fail(actionLabel));
      },
    });

  const stopBits = (r: Row) =>
    ask(
      `Stop "${r.name}"?`,
      `This cancels the BITS download (${fmtBytes(r.bytes_done)} done) and deletes its partial file. ${r.name} may start it again later.`,
      'Stop download',
      () => invoke('cancel_bits', {id: r.source_id}),
      `"${r.name}" stopped.`,
    );

  const pauseUpdates = () =>
    ask(
      'Pause Windows updates?',
      'Asks Windows Update to pause automatic updates. WinWatch then opens Windows Update settings so you can check it is paused (and resume later from there).',
      'Pause updates',
      async () => {
        await invoke('pause_updates');
        await invoke('open_update_settings');
      },
      'Pause requested. Check the Windows Update settings page that just opened.',
    );

  const setHidden = (u: Update, hidden: boolean) =>
    ask(
      hidden ? `Skip "${u.title}"?` : `Bring back "${u.title}"?`,
      hidden
        ? 'Windows will stop offering and downloading this update. You can bring it back from this list at any time.'
        : 'Windows will offer and download this update again.',
      hidden ? 'Skip update' : 'Bring back',
      () => invoke('set_update_hidden', {id: u.id, hidden}).then(() => setUpdates(us => us?.map(x => (x.id === u.id ? {...x, is_hidden: hidden} : x)) ?? us)),
      hidden ? 'Update skipped.' : 'Update brought back.',
    );

  const setLimit = (value: string) => {
    const kbs = Number(value);
    ask(
      kbs === 0 ? 'Remove the speed limit?' : `Limit background downloads to ${fmtSpeed(kbs * 1000)}?`,
      'Applies to Windows Update, Store and Office downloads that run in the background (Delivery Optimization). Foreground downloads are not affected.',
      'Apply',
      () => invoke('set_bandwidth', {kbs}).then(() => setStatus(s => (s ? {...s, bandwidth: [kbs, 0]} : s))),
      kbs === 0 ? 'Speed limit removed.' : `Background downloads limited to ${fmtSpeed(kbs * 1000)}.`,
    );
  };

  // DO "Caching" = a leftover partial file in DO's cache, not a running download (seen 2026-12-01: 13 such jobs while Windows said "up to date").
  // It shows up again here as soon as its bytes move.
  const isIdleCache = (r: Row) => r.source === 'do' && r.state === 'Caching' && r.bps === 0;
  const shown = (rows ?? []).filter(r => !isIdleCache(r));
  const cached = (rows ?? []).filter(isIdleCache);
  const active = shown.filter(r => r.bps > 0 || r.state === 'Downloading' || r.state === 'Transferring');
  const totalBps = shown.reduce((s, r) => s + r.bps, 0);
  // A percent set elsewhere (Windows Settings, or older WinWatch) shows as its own entry; choosing a speed replaces it.
  const [kbs, pct] = status?.bandwidth ?? [0, 0];
  const limit = status?.bandwidth ? (kbs === 0 && pct > 0 && pct < 100 ? 'pct' : String(kbs)) : null;

  const columns: TableColumn<Row>[] = [
    {
      key: 'name',
      header: 'Download',
      width: proportional(2, {minWidth: 200}),
      renderCell: r => (
        <VStack gap={0.5}>
          <HStack gap={2} vAlign="center">
            <StatusDot variant={r.bps > 0 ? 'success' : 'neutral'} label={r.state} isPulsing={r.bps > 0} />
            <Text weight="semibold">{r.name}</Text>
          </HStack>
          <HStack gap={2} vAlign="center">
            <Token size="sm" label={SOURCE[r.source].label} color={SOURCE[r.source].color} />
            <Text type="supporting" color="secondary" maxLines={1}>{r.url_host}</Text>
          </HStack>
        </VStack>
      ),
    },
    {key: 'caller', header: 'Started by', renderCell: r => <Text color="secondary" maxLines={2}>{r.caller || '—'}</Text>},
    {
      key: 'bytes_done',
      header: 'Progress',
      width: pixel(200),
      renderCell: r =>
        r.bytes_total > 0 ? (
          <VStack gap={1}>
            <ProgressBar label={`${r.name} progress`} isLabelHidden value={r.bytes_done} max={r.bytes_total} variant={r.bps > 0 ? 'accent' : 'neutral'} />
            <Text type="supporting" color="secondary" hasTabularNumbers>
              {fmtBytes(r.bytes_done)} of {fmtBytes(r.bytes_total)} · {Math.round((r.bytes_done / r.bytes_total) * 100)}% · {r.state}
            </Text>
          </VStack>
        ) : (
          <Text type="supporting" color="secondary" hasTabularNumbers>{fmtBytes(r.bytes_done)} so far · {r.state}</Text>
        ),
    },
    {key: 'bps', header: 'Speed', align: 'end', width: pixel(100), renderCell: r => <Text hasTabularNumbers>{fmtSpeed(r.bps)}</Text>},
    {
      key: 'action',
      header: '',
      align: 'end',
      width: pixel(150),
      renderCell: r =>
        r.source === 'bits' ? (
          <Button size="sm" variant="destructive" label="Stop" onClick={() => stopBits(r)} />
        ) : r.name === 'Windows Update' ? (
          <Button size="sm" label="Pause updates" onClick={pauseUpdates} />
        ) : null,
    },
  ];

  const updateColumns: TableColumn<Update>[] = [
    {key: 'title', header: 'Update', renderCell: u => <Text hasStrikethrough={u.is_hidden}>{u.title}</Text>},
    {key: 'max_download_bytes', header: 'Size', align: 'end', width: pixel(100), renderCell: u => <Text hasTabularNumbers>{u.max_download_bytes ? fmtBytes(u.max_download_bytes) : '—'}</Text>},
    {
      key: 'is_downloaded',
      header: 'Status',
      width: pixel(140),
      renderCell: u => <Token size="sm" label={u.is_hidden ? 'Skipped' : u.is_downloaded ? 'Downloaded' : 'Not downloaded'} color={u.is_hidden ? 'gray' : u.is_downloaded ? 'green' : 'default'} />,
    },
    {
      key: 'id',
      header: '',
      align: 'end',
      width: pixel(150),
      renderCell: u =>
        u.is_hidden ? <Button size="sm" label="Bring back" onClick={() => setHidden(u, false)} /> : <Button size="sm" variant="destructive" label="Skip update" onClick={() => setHidden(u, true)} />,
    },
  ];

  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={1}>
            <Heading level={1}>Now</Heading>
            <Text color="secondary">What Windows is downloading in the background right now. Refreshes every 10 seconds.</Text>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent padding={6}>
          <VStack gap={6}>
            {status && !status.is_admin && (
              <Banner
                status="warning"
                title="Running without administrator rights"
                description="Chrome and Edge downloads run as SYSTEM, so they are hidden. Stopping downloads, skipping updates and the speed limit also need admin."
                endContent={<Button size="sm" label="Restart as administrator" onClick={() => invoke('relaunch_as_admin').catch(fail('Restart'))} />}
                collapsible={false}
              />
            )}
            {error && <Banner status="error" title="Could not read downloads" description={error} collapsible={false} />}

            <Grid columns={{minWidth: 200}} gap={4}>
              <Card padding={4}>
                <VStack gap={1}>
                  <Text type="label" color="secondary">Active downloads</Text>
                  <Heading level={2}>{rows ? String(active.length) : '…'}</Heading>
                  <Text type="supporting" color="secondary">{rows ? `${shown.length} shown below` : 'Reading…'}</Text>
                </VStack>
              </Card>
              <Card padding={4}>
                <VStack gap={1}>
                  <Text type="label" color="secondary">Total speed</Text>
                  <Heading level={2}>{fmtSpeed(totalBps)}</Heading>
                  <Text type="supporting" color="secondary">Measured between refreshes</Text>
                </VStack>
              </Card>
              <Card padding={4}>
                <VStack gap={2}>
                  <Text type="label" color="secondary">Background speed limit</Text>
                  <Selector
                    label="Background download speed limit"
                    isLabelHidden
                    size="sm"
                    value={limit ?? undefined}
                    onChange={v => v && v !== limit && v !== 'pct' && setLimit(v)}
                    isDisabled={limit === null}
                    isLoading={status === null}
                    options={[
                      ...(limit === 'pct' ? [{value: 'pct', label: `${pct}% of measured speed`}] : []),
                      ...[...new Set([500, 1000, 2000, 5000, ...(kbs ? [kbs] : [])])].sort((a, b) => a - b).map(k => ({value: String(k), label: fmtSpeed(k * 1000)})),
                      {value: '0', label: 'No limit'},
                    ]}
                  />
                  <Text type="supporting" color="secondary">Windows Update, Store, Office</Text>
                </VStack>
              </Card>
            </Grid>

            <Table<Row>
              data={shown}
              columns={columns}
              idKey="source_id"
              hasHover
              emptyState={<Text color="secondary">{rows ? 'Nothing is downloading.' : 'Reading downloads…'}</Text>}
            />
            {cached.length > 0 && (
              <Text type="supporting" color="secondary">
                Not downloading: {cached.length} unfinished files ({fmtBytes(cached.reduce((s, r) => s + r.bytes_done, 0))}) are kept in the Delivery
                Optimization cache. Windows reuses or deletes them itself.
              </Text>
            )}

            <VStack gap={2}>
              <HStack gap={3} vAlign="center" hAlign="between">
                <VStack gap={0.5}>
                  <Heading level={3}>Pending Windows updates</Heading>
                  <Text type="supporting" color="secondary">From Windows Update itself, with their real names. Checking takes about a minute.</Text>
                </VStack>
                <Button size="sm" label="Check again" isLoading={updates === null} onClick={refreshUpdates} />
              </HStack>
              <Table<Update>
                data={updates ?? []}
                columns={updateColumns}
                idKey="id"
                density="compact"
                emptyState={<Text color="secondary">{updates ? 'No pending updates.' : 'Asking Windows Update…'}</Text>}
              />
            </VStack>
          </VStack>
          {confirm.element}
        </LayoutContent>
      }
    />
  );
}
