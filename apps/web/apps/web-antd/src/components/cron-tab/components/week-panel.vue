<script lang="ts" setup>
import type { CronItem, CronLoop, CronRange } from '../types';

import { Form, InputNumber, RadioButton, RadioGroup, Select } from 'ant-design-vue';

import { CronDataDefault } from '../types';

defineOptions({ name: 'CronWeekPanel' });

type WeekItem = CronItem & { last: string };

const props = defineProps<{ value: WeekItem }>();

const emit = defineEmits<{ 'update:value': [WeekItem] }>();

const weekOptions = CronDataDefault.week;

function update(patch: Partial<WeekItem>) {
  emit('update:value', { ...props.value, ...patch });
}

function updateRange(patch: Partial<CronRange>) {
  update({ range: { ...props.value.range, ...patch } });
}

function updateLoop(patch: Partial<CronLoop>) {
  update({ loop: { ...props.value.loop, ...patch } });
}
</script>

<template>
  <Form>
    <Form.Item label="类型">
      <RadioGroup :value="value.type" @change="(e) => update({ type: e.target.value })">
        <RadioButton value="0">任意值</RadioButton>
        <RadioButton value="1">范围</RadioButton>
        <RadioButton value="2">间隔</RadioButton>
        <RadioButton value="3">指定</RadioButton>
        <RadioButton value="4">本月最后一周</RadioButton>
        <RadioButton value="5">不指定</RadioButton>
      </RadioGroup>
    </Form.Item>
    <Form.Item v-if="value.type === '1'" label="范围">
      <Select
        :value="value.range.start"
        @change="(v) => updateRange({ start: v as string })"
      >
        <Select.Option
          v-for="(item, index) in weekOptions"
          :key="index"
          :label="item.label"
          :value="item.value"
        />
      </Select>
      <span style="padding: 0 15px">-</span>
      <Select
        :value="value.range.end"
        @change="(v) => updateRange({ end: v as string })"
      >
        <Select.Option
          v-for="(item, index) in weekOptions"
          :key="index"
          :label="item.label"
          :value="item.value"
        />
      </Select>
    </Form.Item>
    <Form.Item v-if="value.type === '2'" label="间隔">
      第
      <InputNumber
        :value="value.loop.start"
        :max="4"
        :min="1"
        controls-position="right"
        @change="(v) => updateLoop({ start: v })"
      />
      周的星期
      <Select
        :value="value.loop.end"
        @change="(v) => updateLoop({ end: v as string })"
      >
        <Select.Option
          v-for="(item, index) in weekOptions"
          :key="index"
          :label="item.label"
          :value="item.value"
        />
      </Select>
      执行一次
    </Form.Item>
    <Form.Item v-if="value.type === '3'" label="指定">
      <Select
        :value="value.appoint"
        mode="multiple"
        style="width: 100%"
        @change="(v) => update({ appoint: v as string[] })"
      >
        <Select.Option
          v-for="(item, index) in weekOptions"
          :key="index"
          :label="item.label"
          :value="item.value"
        />
      </Select>
    </Form.Item>
    <Form.Item v-if="value.type === '4'" label="最后一周">
      <Select :value="value.last" @change="(v) => update({ last: v as string })">
        <Select.Option
          v-for="(item, index) in weekOptions"
          :key="index"
          :label="item.label"
          :value="item.value"
        />
      </Select>
    </Form.Item>
  </Form>
</template>
