import {Layout, LayoutContent, LayoutHeader} from '@astryxdesign/core/Layout';
import {VStack, HStack} from '@astryxdesign/core/Stack';
import {Card} from '@astryxdesign/core/Card';
import {Text} from '@astryxdesign/core/Text';
import {Heading} from '@astryxdesign/core/Heading';
import {Table} from '@astryxdesign/core/Table';
import {pixel, type TableColumn} from '@astryxdesign/core/Table';
import {Button} from '@astryxdesign/core/Button';
import {Token} from '@astryxdesign/core/Token';
import {useToast} from '@astryxdesign/core/Toast';
import {useImperativeAlertDialog} from '@astryxdesign/core/AlertDialog';
import {LineChart, Line, XAxis, YAxis, CartesianGrid, Tooltip, ResponsiveContainer, ReferenceArea} from 'recharts';
import {FREE_SPACE, DROPS, DO_CACHE_BYTES, type Cause} from '../data';
import {fmtBytes, fmtTime, isProtected} from '../format';

// Chart styling copied from the Astryx dashboard template: theme tokens with fallbacks.
const AXIS_TICK = {fontSize: 'var(--font-size-sm, 12px)', fill: 'var(--color-text-secondary, #445564)'};
const GRID_STROKE = 'var(--color-border, rgba(5, 54, 89, 0.1))';
const BLUE = 'var(--color-data-categorical-blue, #0171E3)';
const DROP_FILL = 'var(--color-data-categorical-orange, #EB6E00)';

export function TimelinePage() {
  const showToast = useToast();
  const confirm = useImperativeAlertDialog();

  const deletePath = (c: Cause) =>
    confirm.show({
      title: 'Delete permanently?',
      description: `${c.path} (${fmtBytes(c.bytes)}) will be deleted permanently. It does not go to the Recycle Bin and cannot be undone.`,
      actionLabel: 'Delete permanently',
      onAction: () => {
        confirm.hide();
        showToast({body: `Demo: ${c.path} would be deleted here.`});
      },
    });

  const clearCache = () =>
    confirm.show({
      title: 'Clear Delivery Optimization cache?',
      description: `Windows keeps ${fmtBytes(DO_CACHE_BYTES)} of already-downloaded update files to share with other PCs. Clearing it frees that space; Windows downloads them again if it needs them.`,
      actionLabel: 'Clear cache',
      onAction: () => {
        confirm.hide();
        showToast({body: 'Demo: Delete-DeliveryOptimizationCache would run here.'});
      },
    });

  const causeColumns: TableColumn<Cause>[] = [
    {key: 'path', header: 'Grew', renderCell: c => <Text maxLines={1} wordBreak="break-all">{c.path}</Text>},
    {
      key: 'linkedTo',
      header: 'Because of',
      width: pixel(220),
      renderCell: c => (c.linkedTo ? <Token size="sm" color="blue" label={c.linkedTo} /> : <Text color="secondary">Not linked to a download</Text>),
    },
    {key: 'bytes', header: 'Size', align: 'end', width: pixel(100), renderCell: c => <Text hasTabularNumbers>+{fmtBytes(c.bytes)}</Text>},
    {
      key: 'action',
      header: '',
      align: 'end',
      width: pixel(130),
      renderCell: c =>
        isProtected(c.path) ? (
          <Button size="sm" variant="ghost" label="Protected" isDisabled tooltip="System folder: WinWatch never deletes here." />
        ) : (
          <Button size="sm" variant="destructive" label="Delete" onClick={() => deletePath(c)} />
        ),
    },
  ];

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
            <Card padding={6}>
              <VStack gap={4}>
                <VStack gap={1}>
                  <Heading level={3}>C: free space</Heading>
                  <Text type="supporting" color="secondary">Shaded areas are drops explained below.</Text>
                </VStack>
                <ResponsiveContainer width="100%" height={260}>
                  <LineChart data={FREE_SPACE} margin={{top: 12, right: 16, left: 0, bottom: 4}}>
                    <CartesianGrid horizontal vertical={false} stroke={GRID_STROKE} />
                    {DROPS.map(d => (
                      <ReferenceArea key={d.id} x1={d.from} x2={d.to} fill={DROP_FILL} fillOpacity={0.12} />
                    ))}
                    <XAxis
                      dataKey="t"
                      type="number"
                      domain={['dataMin', 'dataMax']}
                      tickFormatter={(t: number) => new Intl.DateTimeFormat(undefined, {weekday: 'short'}).format(t)}
                      tick={AXIS_TICK}
                      axisLine={false}
                      tickLine={false}
                    />
                    <YAxis tick={AXIS_TICK} axisLine={false} tickLine={false} width={64} tickFormatter={fmtBytes} domain={['dataMin - 2e9', 'dataMax + 2e9']} />
                    <Tooltip
                      formatter={v => [fmtBytes(Number(v)), 'Free']}
                      labelFormatter={t => fmtTime(Number(t))}
                      cursor={{stroke: GRID_STROKE}}
                    />
                    <Line type="linear" dataKey="free" stroke={BLUE} strokeWidth={1.5} dot={false} isAnimationActive={false} />
                  </LineChart>
                </ResponsiveContainer>
              </VStack>
            </Card>

            <Card padding={4}>
              <HStack gap={4} vAlign="center" hAlign="between">
                <VStack gap={0.5}>
                  <Text weight="semibold">Delivery Optimization cache: {fmtBytes(DO_CACHE_BYTES)}</Text>
                  <Text type="supporting" color="secondary">Old Windows Update files kept to share with other PCs.</Text>
                </VStack>
                <Button label="Clear cache" onClick={clearCache} />
              </HStack>
            </Card>

            {DROPS.map(d => (
              <VStack key={d.id} gap={2}>
                <HStack gap={2} vAlign="center">
                  <Heading level={3}>−{fmtBytes(d.bytes)}</Heading>
                  <Text color="secondary">{fmtTime(d.from)} → {fmtTime(d.to, false)}</Text>
                </HStack>
                <Table<Cause> data={d.causes} columns={causeColumns} idKey="path" density="compact" textOverflow="truncate" />
              </VStack>
            ))}
          </VStack>
          {confirm.element}
        </LayoutContent>
      }
    />
  );
}
