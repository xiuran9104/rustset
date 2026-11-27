<script lang="ts" setup>
import type { CronItem, CronLoop, CronRange } from '../types';

import { Form, InputNumber, RadioButton, RadioGroup, Select } from 'ant-design-vue';

import { CronDataDefault } from '../types';

defineOptions({ name: 'CronDayPanel' });

const props = defineProps<{ value: CronItem }>();

const emit = defineEmits<{ 'update:value': [CronItem] }>();

const appointOptions = CronDataDefault.day;

function update(patch: Partial<CronItem>) {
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
        <RadioButton value="4">本月最后一天</RadioButton>
        <RadioButton value="5">不指定</RadioButton>
      </RadioGroup>
    </Form.Item>
    <Form.Item v-if="value.type === '1'" label="范围">
      <InputNumber
        :value="value.range.start"
        :max="31"
        :min="1"
        controls-position="right"
        @change="(v) => updateRange({ start: v })"
      />
      <span style="padding: 0 15px">-</span>
      <InputNumber
        :value="value.range.end"
        :max="31"
        :min="1"
        controls-position="right"
        @change="(v) => updateRange({ end: v })"
      />
    </Form.Item>
    <Form.Item v-if="value.type === '2'" label="间隔">
      <InputNumber
        :value="value.loop.start"
        :max="31"
        :min="1"
        controls-position="right"
        @change="(v) => updateLoop({ start: v })"
      />
      号开始，每
      <InputNumber
        :value="value.loop.end"
        :max="31"
        :min="1"
        controls-position="right"
        @change="(v) => updateLoop({ end: v })"
      />
      天执行一次
    </Form.Item>
    <Form.Item v-if="value.type === '3'" label="指定">
      <Select
        :value="value.appoint"
        mode="multiple"
        style="width: 100%"
        @change="(v) => update({ appoint: v as string[] })"
      >
        <Select.Option
          v-for="(item, index) in appointOptions"
          :key="index"
          :label="item"
          :value="item"
        />
      </Select>
    </Form.Item>
  </Form>
</template>
