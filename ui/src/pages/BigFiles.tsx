import {useEffect, useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {Banner} from '@astryxdesign/core/Banner';
import {Layout, LayoutContent, LayoutHeader} from '@astryxdesign/core/Layout';
import {VStack} from '@astryxdesign/core/Stack';
import {Text} from '@astryxdesign/core/Text';
import {Heading} from '@astryxdesign/core/Heading';
import {Table, useTableSortable, useTableSortableState} from '@astryxdesign/core/Table';
import {pixel, type TableColumn} from '@astryxdesign/core/Table';
import {Button} from '@astryxdesign/core/Button';
import {useToast} from '@astryxdesign/core/Toast';
import {useImperativeAlertDialog} from '@astryxdesign/core/AlertDialog';
import {LineChart, Line, YAxis, ResponsiveContainer} from 'recharts';
import {fmtBytes, isProtected} from '../format';

// Shape of winwatch_core::BigFile (ui/src-tauri/src/lib.rs `big_files`): one size per daily scan, oldest first.
type BigFile = {path: string; bytes: number; history: number[]};

const WSL_NOTE = 'WSL disk. Deleting it deletes your Linux install; shrink it with WSL tools instead.';
const noteFor = (path: string) => (/\\ext4\.vhdx$/i.test(path) ? WSL_NOTE : undefined);

const BLUE = 'var(--color-data-categorical-blue, #0171E3)';

function Sparkline({data}: {data: number[]}) {
  return (
    <ResponsiveContainer width="100%" height={32}>
      <LineChart data={data.map((v, i) => ({i, v}))} margin={{top: 4, right: 0, left: 0, bottom: 2}}>
        {/* Fit the scale to the data, otherwise a 19 GB file growing 2 GB looks flat. */}
        <YAxis hide domain={['dataMin', 'dataMax']} />
        <Line type="linear" dataKey="v" stroke={BLUE} strokeWidth={1.25} dot={false} isAnimationActive={false} />
      </LineChart>
    </ResponsiveContainer>
  );
}

export function BigFilesPage() {
  const showToast = useToast();
  const confirm = useImperativeAlertDialog();
  const [files, setFiles] = useState<BigFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    invoke<BigFile[]>('big_files').then(setFiles, e => setError(String(e)));
  }, []);
  const {sortedData, sortConfig} = useTableSortableState<BigFile>({
    data: files ?? [],
    defaultSort: [{sortKey: 'bytes', direction: 'descending'}],
  });
  const sortPlugin = useTableSortable<BigFile>(sortConfig);

  const deleteFile = (f: BigFile) =>
    confirm.show({
      title: 'Delete permanently?',
      description: `${noteFor(f.path) ? noteFor(f.path) + ' ' : ''}${f.path} (${fmtBytes(f.bytes)}) will be deleted permanently. It does not go to the Recycle Bin and cannot be undone.`,
      actionLabel: 'Delete permanently',
      onAction: () => {
        confirm.hide();
        invoke('delete_path', {path: f.path}).then(() => {
          showToast({body: `Deleted ${f.path}.`});
          setFiles(fs => fs?.filter(x => x.path !== f.path) ?? fs);
        }, e => showToast({body: `Delete failed: ${String(e)}`, type: 'error'}));
      },
    });

  const columns: TableColumn<BigFile>[] = [
    {
      key: 'path',
      header: 'File or folder',
      sortable: true,
      renderCell: f => (
        <VStack gap={0.5}>
          <Text maxLines={1} wordBreak="break-all">{f.path}</Text>
          {noteFor(f.path) && <Text type="supporting" color="secondary">{noteFor(f.path)}</Text>}
        </VStack>
      ),
    },
    {key: 'history', header: 'Last 7 scans', width: pixel(140), renderCell: f => <Sparkline data={f.history} />},
    {
      key: 'growth',
      header: 'Change',
      align: 'end',
      width: pixel(100),
      renderCell: f => {
        const growth = f.bytes - f.history[0];
        return <Text hasTabularNumbers color={growth > 0 ? 'primary' : 'secondary'}>{growth > 0 ? `+${fmtBytes(growth)}` : '—'}</Text>;
      },
    },
    {key: 'bytes', header: 'Size', align: 'end', width: pixel(100), sortable: true, renderCell: f => <Text hasTabularNumbers weight="semibold">{fmtBytes(f.bytes)}</Text>},
    {
      key: 'action',
      header: '',
      align: 'end',
      width: pixel(130),
      renderCell: f =>
        isProtected(f.path) ? (
          <Button size="sm" variant="ghost" label="Protected" isDisabled tooltip="System file or folder: WinWatch never deletes it." />
        ) : (
          <Button size="sm" variant="destructive" label="Delete" onClick={() => deleteFile(f)} />
        ),
    },
  ];

  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={1}>
            <Heading level={1}>Big files</Heading>
            <Text color="secondary">Files of 100 MB or more on C:, from the daily folder scan.</Text>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent padding={6}>
          <VStack gap={4}>
            {error && <Banner status="warning" title="No scan to show" description={error} collapsible={false} />}
            <Table<BigFile>
              data={sortedData}
              columns={columns}
              idKey="path"
              hasHover
              plugins={{sort: sortPlugin}}
              emptyState={<Text color="secondary">{files ? 'No folder scan yet. WinWatch scans C: once a day; it takes a few minutes.' : 'Reading…'}</Text>}
            />
          </VStack>
          {confirm.element}
        </LayoutContent>
      }
    />
  );
}
